use std::{
    env,
    fmt::Write as _,
    io::Write as _,
    process::{Command, Stdio},
    sync::Arc,
    thread,
};

use rslang::{
    capability::{
        CapabilityName, CapabilitySet, CapabilityValueInterner, RequirementOptions,
        do_requested_capabilities_raise_target_version_above_profile, has_target_atom,
        latest_glsl_atom, latest_hlsl_atom, latest_metal_atom, latest_spirv_atom, stage_atoms,
        target_atoms,
    },
    profile::{
        Profile, atom_from_stage, find_stage_by_name, hlsl_profile_name, is_raytracing_stage,
        stage_name, stage_text,
    },
    uint_set::UIntSet,
};

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

fn unhex(value: &str) -> Vec<u8> {
    (0..value.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&value[i..i + 2], 16).unwrap())
        .collect()
}

fn write_words(out: &mut String, set: &UIntSet) {
    write!(out, "{}:", set.blocks().len()).unwrap();
    for word in set.blocks() {
        write!(out, "{word},").unwrap();
    }
}

fn write_set(out: &mut String, set: &CapabilitySet) {
    write!(
        out,
        "{} {} {} {} {} ",
        u8::from(set.is_empty()),
        u8::from(set.is_invalid()),
        set.hash_code(),
        set.unique_implied_stage().raw(),
        hex(&set.diagnostic_text()),
    )
    .unwrap();
    for (key, target) in &set.targets {
        write!(out, "{}={}[", key.raw(), target.target.raw()).unwrap();
        for (key, stage) in &target.stages {
            write!(out, "{}={}(", key.raw(), stage.stage.raw()).unwrap();
            if let Some(atoms) = &stage.atoms {
                write_words(out, atoms);
            }
            out.push(')');
        }
        out.push(']');
    }
    out.push('\n');
}

fn write_tables(out: &mut String) {
    use rslang::capability::CapabilityAtom;
    write!(out, "A {} ", CapabilityAtom::COUNT).unwrap();
    write_words(out, &target_atoms());
    out.push(' ');
    write_words(out, &stage_atoms());
    out.push('\n');
    let hlsl = CapabilityAtom::lookup_exact(b"hlsl").unwrap();
    let glsl = CapabilityAtom::lookup_exact(b"glsl").unwrap();
    let mut target = hlsl;
    let empty = UIntSet::default();
    let mut both = UIntSet::default();
    both.add_range([hlsl.raw().into(), glsl.raw().into()]);
    for set in [&empty, &both] {
        let found = has_target_atom(set, &mut target);
        writeln!(out, "H {} {}", u8::from(found), target.raw()).unwrap();
    }
    writeln!(
        out,
        "V {} {} {} {}",
        latest_spirv_atom().raw(),
        latest_metal_atom().raw(),
        latest_hlsl_atom().raw(),
        latest_glsl_atom().raw(),
    )
    .unwrap();
    for raw in 0..CapabilityAtom::COUNT {
        let atom = CapabilityAtom::from_raw(raw).unwrap();
        writeln!(
            out,
            "C {raw} {} {} {} {} {}",
            u8::from(atom.is_direct_child_of_abstract()),
            u8::from(atom.is_spirv_version()),
            u8::from(atom.is_target_version()),
            u8::from(atom.is_spirv_extension()),
            atom.cuda_sm_version().raw_value(),
        )
        .unwrap();
    }
    for raw in 0..CapabilityName::COUNT as u16 {
        let name = CapabilityName::from_raw(raw).unwrap();
        let info = name.info();
        let sets: Vec<_> = name.canonical_representation().collect();
        write!(
            out,
            "{raw} {} {} {} {} {} {} {} {} ",
            info.flavor as i32,
            info.abstract_base.raw(),
            info.rank,
            CapabilityName::lookup(info.name).raw(),
            u8::from(name.is_internal()),
            name.canonical_stage()
                .map_or(-1, |atom| i32::from(atom.raw())),
            hex(info.name),
            sets.len(),
        )
        .unwrap();
        for set in sets {
            write_words(out, &set);
            out.push(' ');
        }
        out.push('\n');
    }
}

fn write_operations(out: &mut String, left: &CapabilitySet, right: &CapabilitySet) {
    writeln!(
        out,
        "{} {} {} {} {}",
        u8::from(left == right),
        u8::from(left.is_incompatible_with(right)),
        u8::from(left.implies(right)),
        u8::from(left.at_least_one_set_implied_in_other(right)),
        u8::from(left.join_with_other_will_change_this(right)),
    )
    .unwrap();
    let mut set = left.clone();
    write_set(out, set.join(right));
    set.clone_from(left);
    set.union_with(right);
    write_set(out, &set);
    set.clone_from(left);
    set.non_destructive_join(right);
    write_set(out, &set);
    write_set(out, &left.targets_missing_from(right));
    write_set(out, &left.stages_missing_from(right));
    for options in [
        RequirementOptions::AvailableCanHaveSubsetOfAbstractAtoms,
        RequirementOptions::MustHaveEqualAbstractAtoms,
    ] {
        let mut failed = UIntSet::default();
        let result = CapabilitySet::check_requirement(options, left, right, &mut failed);
        write!(out, "{} ", result as i32).unwrap();
        write_words(out, &failed);
        out.push('\n');
    }
}

fn diagnostic_row(out: &mut String, native: &str) {
    let mut values = native.split_ascii_whitespace();
    let code = values.next().unwrap();
    let name = unhex(values.next().unwrap());
    if code == "P" {
        let profile = Profile::look_up(&name);
        write!(
            out,
            "P {} {} {} {} {} {} {} ",
            hex(&name),
            profile.raw,
            profile.stage().raw(),
            profile.version().raw(),
            profile.family().raw(),
            hex(profile.name()),
            hex(&hlsl_profile_name(&profile)),
        )
        .unwrap();
        write_set(out, &profile.capability_name());
    } else {
        let stage = find_stage_by_name(&name);
        writeln!(
            out,
            "S {} {} {} {} {} {}",
            hex(&name),
            stage.raw(),
            atom_from_stage(stage).raw(),
            u8::from(is_raytracing_stage(stage)),
            hex(stage_text(stage)),
            hex(stage_name(stage).unwrap()),
        )
        .unwrap();
    }
}

fn write_case(input: &mut String, names: &[&[u8]]) -> CapabilitySet {
    write!(input, " {}", names.len()).unwrap();
    let names: Vec<_> = names
        .iter()
        .map(|name| {
            let atom = CapabilityName::lookup(name);
            assert_ne!(
                atom,
                CapabilityName::INVALID,
                "unknown capability {}",
                String::from_utf8_lossy(name)
            );
            write!(input, " {}", atom.raw()).unwrap();
            atom
        })
        .collect();
    CapabilitySet::from_capabilities(names)
}

#[test]
#[ignore = "requires the compiler capability probe built by GitHub Actions"]
fn matches_pinned_capabilities_and_profiles() {
    let executable = env::var_os("RSLANG_CAPABILITY_PROBE").expect("set RSLANG_CAPABILITY_PROBE");
    let mut input = String::from("T\nP\n");
    let mut expected = String::new();
    let cases: &[&[&[u8]]] = &[
        &[],
        &[b"hlsl"],
        &[b"glsl"],
        &[b"metal"],
        &[b"hlsl", b"glsl"],
        &[b"_sm_6_0", b"compute"],
        &[b"_sm_6_7", b"compute"],
        &[b"_sm_6_0", b"vertex"],
        &[b"spirv_1_3"],
        &[b"spirv_1_5", b"raygen"],
        &[b"spirv_1_6", b"anyhit"],
        &[b"mesh"],
        &[b"fragment"],
        &[b"_cuda_sm_8_9"],
    ];
    for left in cases {
        for right in cases {
            input.push('O');
            let left = write_case(&mut input, left);
            let right = write_case(&mut input, right);
            input.push('\n');
            write_operations(&mut expected, &left, &right);
        }
    }
    for (left, right, target) in [
        (6, 5, 6),
        (5, 6, 6),
        (7, 5, 6),
        (0, 0, 1),
        (0, 4, 1),
        (2, 1, 2),
        (8, 9, 10),
    ] {
        input.push('B');
        let left = write_case(&mut input, cases[left]);
        let right = write_case(&mut input, cases[right]);
        let target = write_case(&mut input, cases[target]);
        input.push('\n');
        let mut equal = false;
        let better = left.is_better_for_target(&right, &target, &mut equal);
        writeln!(expected, "{} {}", u8::from(better), u8::from(equal)).unwrap();
    }

    for (profile, version, request) in [
        (5, b"_sm_4_0".as_slice(), &[b"_sm_6_7".as_slice()][..]),
        (
            5,
            b"_sm_4_0".as_slice(),
            &[b"spirv_1_5".as_slice(), b"_sm_6_7"][..],
        ),
        (5, b"_sm_4_0".as_slice(), &[b"_sm_6_0".as_slice()][..]),
        (8, b"_spirv_1_0".as_slice(), &[b"spirv_1_5".as_slice()][..]),
        (8, b"_GLSL_130".as_slice(), &[b"glsl".as_slice()][..]),
    ] {
        input.push('V');
        let profile = write_case(&mut input, cases[profile]);
        let version = CapabilityName::lookup(version).as_atom().unwrap();
        write!(input, " {} {}", version.raw(), request.len()).unwrap();
        let request: Vec<_> = request
            .iter()
            .map(|name| {
                let name = CapabilityName::lookup(name);
                write!(input, " {}", name.raw()).unwrap();
                name
            })
            .collect();
        input.push('\n');
        let raised = do_requested_capabilities_raise_target_version_above_profile(
            &profile, &request, version,
        );
        writeln!(expected, "{}", u8::from(raised)).unwrap();
    }
    for (glsl, spirv) in [(2, 8), (2, 9), (2, 10), (1, 8), (2, 0)] {
        input.push('G');
        let mut glsl = write_case(&mut input, cases[glsl]);
        let spirv = write_case(&mut input, cases[spirv]);
        input.push('\n');
        glsl.add_spirv_version_from_other_as_glsl_spirv_version(&spirv);
        write_set(&mut expected, &glsl);
    }

    let mut child = Command::new(executable)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = thread::spawn(move || stdin.write_all(input.as_bytes()));
    let native = child.wait_with_output().unwrap();
    assert!(
        native.status.success(),
        "native probe exited with {}",
        native.status
    );
    writer.join().unwrap().unwrap();
    let native = String::from_utf8(native.stdout).unwrap();
    let mut actual = native.lines();
    let mut tables = String::new();
    write_tables(&mut tables);
    for row in tables.lines() {
        assert_eq!(actual.next(), Some(row));
    }
    let mut profile_count = 0;
    let mut stage_count = 0;
    let first_operation = loop {
        let row = actual.next().expect("missing native capability operations");
        if !(row.starts_with("P ") || row.starts_with("S ")) {
            break row;
        }
        let mut translated = String::new();
        diagnostic_row(&mut translated, row);
        assert_eq!(row, translated.strip_suffix('\n').unwrap());
        if row.starts_with("P ") {
            profile_count += 1;
        } else {
            stage_count += 1;
        }
    };
    assert!(profile_count > 100);
    assert_eq!(stage_count, 20);
    for (index, expected) in expected.lines().enumerate() {
        let actual = if index == 0 {
            Some(first_operation)
        } else {
            actual.next()
        };
        assert_eq!(
            actual,
            Some(expected),
            "capability operation row {}",
            index + 1
        );
    }
    assert_eq!(actual.next(), None);
}

#[test]
fn freeze_interns_sorted_operands_and_preserves_thaw_order() {
    let mut interner = CapabilityValueInterner::default();
    let mut set = CapabilitySet::from_capability(CapabilityName::lookup(b"glsl"));
    set.union_with(&CapabilitySet::from_capability(CapabilityName::lookup(
        b"hlsl",
    )));
    let value = set.freeze(&mut interner);
    assert!(Arc::ptr_eq(&value, &set.freeze(&mut interner)));
    assert_eq!(value.thaw(), set);
    assert_eq!(value.compile_target(), set.compile_target());
    assert!(
        value
            .targets
            .windows(2)
            .all(|pair| pair[0].target < pair[1].target)
    );
    assert!(value.implies_val(Some(&value)));

    let mut empty = CapabilitySet::default();
    empty.join_val(Some(&value));
    assert_eq!(empty, set);
    let invalid = CapabilitySet::make_invalid().freeze(&mut interner);
    assert!(invalid.is_invalid());
    assert!(invalid.thaw().is_invalid());
}
