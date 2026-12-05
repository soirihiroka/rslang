#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
# SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""Generate the Rust capability database from Slang's pinned .capdef input."""

import argparse
from dataclasses import dataclass, field
from pathlib import Path
import re

TOKEN = re.compile(r"[A-Za-z_]\w*|0[xX][0-9a-fA-F]+|\d+|[:=+|;]|\S")
COMMENT = re.compile(r"//[^\n]*|/\*.*?\*/", re.S)


@dataclass
class Definition:
    name: str
    flavor: str
    rank: int
    clauses: list[list[int]]
    raw: int = 0
    abstract_base: int | None = None
    conjunctions: list[dict[int, None]] = field(default_factory=list)
    keys: dict[int, None] = field(default_factory=dict)


def read_definitions(path):
    tokens = TOKEN.findall(COMMENT.sub(" ", path.read_text()))
    rows = []
    by_name = {}
    index = 0

    def peek():
        return tokens[index] if index < len(tokens) else None

    def take():
        nonlocal index
        token = peek()
        if token is None:
            raise ValueError("unexpected end of capability definitions")
        index += 1
        return token

    def expect(token):
        actual = take()
        if actual != token:
            raise ValueError(f"expected {token!r}, got {actual!r}")

    def expression():
        disjunction = []
        while True:
            clause = [by_name[take()]]
            while peek() == "+":
                take()
                clause.append(by_name[take()])
            disjunction.append(clause)
            if peek() != "|":
                return disjunction
            take()

    while peek() is not None:
        flavor, name = take(), take()
        if name in by_name:
            raise ValueError(f"duplicate capability {name!r}")
        clauses, rank = [], 0
        if flavor == "alias":
            expect("=")
            clauses = expression()
        elif flavor in {"def", "abstract"}:
            if peek() == ":":
                take()
                clauses = expression()
            if flavor == "def" and peek() == "=":
                take()
                token = take()
                rank = int(token, 16) if token.startswith("0x") else int(token, 10)
        else:
            raise ValueError(f"unknown capability declaration {flavor!r}")
        expect(";")
        by_name[name] = len(rows)
        rows.append(Definition(name, flavor, rank, clauses))

    ordered_indices = []
    for flavor in ("def", "abstract", "alias"):
        ordered_indices.extend(i for i, row in enumerate(rows) if row.flavor == flavor)
    for raw, index in enumerate(ordered_indices, 1):
        row = rows[index]
        row.raw = raw
        if row.flavor == "def" and len(row.clauses) == 1:
            first = row.clauses[0][0]
            if rows[first].flavor == "abstract":
                row.abstract_base = first
    return rows, by_name, ordered_indices


def swap_remove(items, index):
    items[index] = items[-1]
    items.pop()


def expand_definitions(rows, by_name):
    target = by_name["target"]
    stage = by_name["stage"]

    def find_key(conjunction, base):
        for atom in conjunction:
            for key in rows[atom].keys:
                if rows[key].abstract_base == base:
                    return key
        return None

    def share_target_and_stage(first, second):
        for base in (target, stage):
            left = find_key(first, base)
            right = find_key(second, base)
            if left is not None and right is not None and left != right:
                return False
        return True

    def impossible(conjunction):
        populated = set()
        for atom in conjunction:
            base = rows[atom].abstract_base
            if base is not None:
                if base in populated:
                    return True
                populated.add(base)
        return False

    def add_conjunction(disjunction, conjunction):
        if impossible(conjunction):
            return
        replaced_subset = False
        index = 0
        while index < len(disjunction):
            if conjunction.keys() >= disjunction[index].keys():
                swap_remove(disjunction, index)
                replaced_subset = True
            else:
                index += 1
        if not replaced_subset:
            for existing in disjunction:
                if existing.keys() >= conjunction.keys():
                    return
                if share_target_and_stage(existing, conjunction):
                    raise ValueError(f"conjunctions overlap on target and stage: {existing}, {conjunction}")
        disjunction.append(conjunction)

    def join(first, second):
        if not first:
            return second[:]
        if not second:
            return first[:]
        result = []
        for left in first:
            for right in second:
                add_conjunction(result, left | right)
        if not result:
            raise ValueError(f"incompatible conjunctions: {first}, {second}")
        return result

    def remove_implied(disjunction):
        i = 0
        while i < len(disjunction):
            j = 0
            while j < len(disjunction):
                if i == j or not disjunction[i].keys() >= disjunction[j].keys():
                    j += 1
                elif i < j:
                    swap_remove(disjunction, j)
                else:
                    disjunction.pop(j)
                    i -= 1
            i += 1

    def inclusive_join(disjunction, incoming):
        additions = []
        for conjunction in incoming:
            if impossible(conjunction) or any(
                left.keys() >= conjunction.keys() for left in disjunction
            ):
                continue
            for left in disjunction:
                if share_target_and_stage(left, conjunction):
                    additions.append(left | conjunction)
                    break
            else:
                disjunction.append(conjunction)
        if additions:
            disjunction.extend(additions)
            remove_implied(disjunction)

    def update_keys(index):
        row = rows[index]
        for conjunction in row.conjunctions:
            shared_targets = {}
            shared_stages = {}
            already_set_target = False
            for atom in conjunction:
                found_target = False
                for key in rows[atom].keys:
                    base = rows[key].abstract_base
                    if base == target:
                        found_target = True
                        if not already_set_target:
                            shared_targets[key] = None
                    elif base == stage and not already_set_target:
                        # The pinned stage accumulation checks the target flag.
                        shared_stages[key] = None
                # Native intersection operates on copies of the key sets.
                already_set_target |= found_target
            row.keys.update(shared_targets)
            row.keys.update(shared_stages)
        if row.abstract_base is not None:
            row.keys[index] = None

    def raw(index):
        return rows[index].raw

    for index, row in enumerate(rows):
        disjunction = []
        for clause in row.clauses:
            result = []
            for atom in clause:
                result = join(result, rows[atom].conjunctions)
            inclusive_join(disjunction, result)

        intrinsic = [{index: None}] if row.flavor == "def" else []
        canonical = [sorted(clause, key=raw) for clause in join(intrinsic, disjunction)]
        canonical.sort(key=lambda clause: tuple(map(raw, clause)))
        row.conjunctions = [dict.fromkeys(clause) for clause in canonical]
        update_keys(index)


def emit_rust(rows, by_name, ordered_indices):
    target, stage = by_name["target"], by_name["stage"]
    targets, stages = [], []
    for row in rows:
        if row.abstract_base == target:
            targets.append(row.raw)
        elif row.abstract_base == stage:
            stages.append(row.raw)
    unique_conjunctions = {}
    definition_conjunctions = {}
    for row in rows:
        serialized = []
        for clause in row.conjunctions:
            atoms = tuple(rows[index].raw for index in clause)
            serialized.append(unique_conjunctions.setdefault(atoms, len(unique_conjunctions)))
        definition_conjunctions[row.raw] = serialized

    print("// Generated by tools/generate-capability-tables.py from pinned Slang.")
    print(f"const ATOM_COUNT: u16 = {1 + sum(row.flavor == 'def' for row in rows)};")
    print(f"#[rustfmt::skip]\nconst TARGET_ATOMS: &[u16] = &{targets};")
    print(f"#[rustfmt::skip]\nconst STAGE_ATOMS: &[u16] = &{stages};")
    print("\n#[rustfmt::skip]\nconst CONJUNCTIONS: &[&[u16]] = &[")
    for atoms in unique_conjunctions:
        print(f"    &{list(atoms)},")
    print("];")
    flavor_names = {"def": "Concrete", "alias": "Alias", "abstract": "Abstract"}
    print("\n#[rustfmt::skip]\nconst DEFINITIONS: &[CapabilityInfo] = &[")
    print('    CapabilityInfo { name: b"Invalid", flavor: CapabilityFlavor::Concrete, abstract_base: CapabilityName(0), rank: 0, disjunction: &[] },')
    for index in ordered_indices:
        row = rows[index]
        base = 0 if row.abstract_base is None else rows[row.abstract_base].raw
        flavor = flavor_names[row.flavor]
        print(
            f'    CapabilityInfo {{ name: b"{row.name}", flavor: CapabilityFlavor::{flavor}, '
            f'abstract_base: CapabilityName({base}), rank: {row.rank}, '
            f'disjunction: &{definition_conjunctions[row.raw]} }},'
        )
    print("];\n\n// End of generated capability tables.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    args = parser.parse_args()
    definitions, names, indices = read_definitions(args.input)
    expand_definitions(definitions, names)
    emit_rust(definitions, names, indices)
