// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-obfuscate-loc.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::{collections::BTreeMap, sync::Arc};

use crate::{
    char_util::hex_char,
    file_system::stable_hash_code_64,
    ir::{IrError, IrModule},
    random_generator,
    source_loc::{PathInfo, SourceLoc, SourceLocType, SourceManager, SourceMapKind, SourceViewRef},
    source_map::{Entry, SourceMap},
    string_slice_pool::Handle,
};

// Both stable hashes use the same recurrence, modulo the word size.
fn mix(hash: u32, bytes: &[u8]) -> u32 {
    hash.wrapping_mul(16_777_619) ^ stable_hash_code_64(bytes) as u32
}

/// Replace each distinct source location by a deterministic shuffled line.
/// Core locations participate in the permutation but not in its seed.
pub fn obfuscate_module_locs(m: &mut IrModule, sources: &SourceManager) -> Result<(), IrError> {
    assert!(m.obfuscated_source_map().is_none());
    let mut groups = BTreeMap::new();
    m.visit_children_preorder(m.root(), |id| -> Result<(), IrError> {
        let loc = m.require(id)?.source_loc;
        if loc.is_valid() {
            groups.entry(loc).or_insert_with(Vec::new).push(id);
        }
        Ok(())
    })?;
    if groups.is_empty() {
        return Ok(());
    }
    let count = i32::try_from(groups.len()).map_err(|_| IrError::Capacity)?;
    let mut root = sources;
    while let Some(parent) = root.parent() {
        root = parent;
    }
    let end_core = root.next_range_start();
    let mut seed = 0;
    let mut map = SourceMap::default();
    let mut entries = Vec::with_capacity(groups.len());
    let mut current: Option<SourceViewRef> = None;
    let mut view_index = None;
    let mut path_index = None;
    let mut previous_path = Handle::NULL;
    for loc in groups.keys().copied() {
        let change = current
            .as_ref()
            .is_none_or(|v| !v.read().unwrap().range().contains(loc));
        if change {
            current = Some(
                sources
                    .find_source_view_recursively(loc)
                    .ok_or(IrError::InvalidPayload)?,
            );
            view_index = None;
            path_index = None;
        }
        let view = current.as_ref().unwrap().read().unwrap();
        if loc >= end_core {
            if change {
                seed = mix(seed, view.view_path_info().name());
            }
            let offset = view.range().offset_of(loc).unwrap() as u32;
            let file = view.file().read().unwrap();
            let line = file.line_index_from_offset(offset);
            let column = file.column_offset(line, offset);
            seed = mix(
                mix(seed, &(line as i32).to_ne_bytes()),
                &column.to_ne_bytes(),
            );
        }

        let spot = view.handle_loc(loc, SourceLocType::Nominal);
        let index = if spot.path == Handle::NULL {
            *view_index.get_or_insert_with(|| map.source_file_index(view.view_path_info().name()))
        } else {
            // The pinned writer looks up the previous directive handle
            // before replacing it, including when moving to a new view.
            if path_index.is_none() || previous_path != spot.path {
                let path = view
                    .source_manager()
                    .get_path_from_handle(previous_path)
                    .unwrap_or_default();
                previous_path = spot.path;
                path_index = Some(map.source_file_index(&path));
            }
            path_index.unwrap()
        };
        entries.push(Entry {
            source_file_index: index as isize,
            source_column: spot.column - 1,
            source_line: spot.line - 1,
            ..Entry::default()
        });
    }
    let mut rng = random_generator::create(seed as i32);
    let mut bytes = [0; 4];
    rng.next_data(&mut bytes);
    for byte in bytes {
        map.file.extend([hex_char(byte & 15), hex_char(byte >> 4)]);
    }
    map.file.extend_from_slice(b"-obfuscated");
    let file =
        sources.create_source_file_with_size(PathInfo::found(map.file.clone()), groups.len());
    let offsets = (0..=count as u32).collect::<Vec<_>>();
    file.write().unwrap().set_line_break_offsets(&offsets);
    let view = sources.create_source_view(file.clone(), None, SourceLoc::default());
    let range = view.read().unwrap().range();
    let mut bag = (0..groups.len()).collect::<Vec<_>>();
    map.line_entries.resize(groups.len(), Entry::default());
    for (ids, entry) in groups.into_values().zip(entries) {
        let choice = rng.next_int32_in_range(0, bag.len() as i32) as usize;
        let line = bag.swap_remove(choice);
        let target = range.loc_at(line as u32).unwrap();
        for id in ids {
            m.set_source_loc(id, target)?;
        }
        map.line_entries[line] = entry;
    }
    map.line_starts = (0..map.line_entries.len()).collect();
    let map = Arc::new(map);
    file.write()
        .unwrap()
        .set_source_map(Some(map.clone()), SourceMapKind::Obfuscated);
    m.set_obfuscated_source_map(Some(map));
    Ok(())
}
