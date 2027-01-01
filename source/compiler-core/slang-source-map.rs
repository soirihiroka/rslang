// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-source-map.{h,cpp} at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::string_slice_pool::{Handle, StringSlicePool, Style};

/// One mapping from a generated column to a position in the original source.
/// Line, column, file, and name indices are zero-based.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Entry {
    pub generated_column: isize,
    pub source_file_index: isize,
    pub source_line: isize,
    pub source_column: isize,
    pub name_index: isize,
}

#[derive(Clone, Debug)]
pub struct SourceMap {
    pub file: Vec<u8>,
    pub source_root: Vec<u8>,
    pub sources: Vec<Handle>,
    pub sources_content: Vec<Handle>,
    pub names: Vec<Handle>,
    pub line_starts: Vec<usize>,
    pub line_entries: Vec<Entry>,
    pub slice_pool: StringSlicePool,
}

impl Default for SourceMap {
    fn default() -> Self {
        Self {
            file: Vec::new(),
            source_root: Vec::new(),
            sources: Vec::new(),
            sources_content: Vec::new(),
            names: Vec::new(),
            line_starts: vec![0],
            line_entries: Vec::new(),
            slice_pool: StringSlicePool::new(Style::Default),
        }
    }
}

impl SourceMap {
    pub const TYPE_GUID: u128 = 0x731383ea_e516_4cc3_a6cf_37d28c245c5e;

    pub fn clear(&mut self) {
        self.file.clear();
        self.source_root.clear();
        self.sources.clear();
        self.sources_content.clear();
        self.names.clear();
        self.line_starts.clear();
        self.line_starts.push(0);
        self.line_entries.clear();
        self.slice_pool.clear();
    }

    pub fn swap_with(&mut self, other: &mut Self) {
        std::mem::swap(self, other);
    }

    pub fn generated_line_count(&self) -> usize {
        self.line_starts.len()
    }

    pub fn entries_for_line(&self, line: usize) -> &[Entry] {
        let start = self.line_starts[line];
        let end = self
            .line_starts
            .get(line + 1)
            .copied()
            .unwrap_or(self.line_entries.len());
        &self.line_entries[start..end]
    }

    /// Advances to a generated line, assigning empty ranges to intervening lines.
    pub fn advance_to_line(&mut self, line: usize) {
        let current = self.generated_line_count() - 1;
        assert!(line >= current);
        self.line_starts.resize(line + 1, self.line_entries.len());
    }

    pub fn add_entry(&mut self, entry: Entry) {
        self.line_entries.push(entry);
    }

    pub fn entry(&self, index: usize) -> &Entry {
        &self.line_entries[index]
    }

    pub fn name_index(&mut self, name: &[u8]) -> usize {
        get_or_add_index(&mut self.slice_pool, &mut self.names, name)
    }

    pub fn source_file_index(&mut self, name: &[u8]) -> usize {
        get_or_add_index(&mut self.slice_pool, &mut self.sources, name)
    }

    pub fn source_file_name(&self, index: usize) -> Option<&[u8]> {
        self.slice_pool.get(self.sources[index])
    }

    /// Finds the closest stored column on the line, using insertion order for ties.
    pub fn find_entry(&self, line: usize, column: isize) -> Option<usize> {
        let start = self.line_starts[line];
        let mut closest_distance = i32::MAX as usize;
        let mut best_index = None;
        for (index, entry) in self.entries_for_line(line).iter().enumerate() {
            let distance = entry.generated_column.abs_diff(column);
            if distance == 0 {
                return Some(start + index);
            }
            if distance < closest_distance {
                closest_distance = distance;
                best_index = Some(start + index);
            }
        }
        best_index
    }
}

fn get_or_add_index(pool: &mut StringSlicePool, indices: &mut Vec<Handle>, name: &[u8]) -> usize {
    let (handle, found) = pool.find_or_add(name);
    if found {
        if let Some(index) = indices.iter().position(|&candidate| candidate == handle) {
            return index;
        }
    }
    let index = indices.len();
    indices.push(handle);
    index
}

fn c_string_prefix(bytes: &[u8]) -> &[u8] {
    bytes.split(|&byte| byte == 0).next().unwrap_or_default()
}

impl SourceMap {
    /// Compares a map with the pinned Slang comparison, including entry order.
    ///
    /// With different slice pools, the pinned comparison can be asymmetric.
    /// This method returns false when the comparison would require an
    /// uninitialized upstream remap entry.
    pub fn equals(&self, other: &Self) -> bool {
        if std::ptr::eq(self, other) {
            return true;
        }
        if c_string_prefix(&self.file) != c_string_prefix(&other.file)
            || c_string_prefix(&self.source_root) != c_string_prefix(&other.source_root)
            || self.line_starts != other.line_starts
        {
            return false;
        }
        if self.slice_pool == other.slice_pool {
            return self.sources == other.sources
                && self.sources_content == other.sources_content
                && self.names == other.names
                && self.line_entries == other.line_entries;
        }

        // The pinned cross-pool comparison initializes only the reserved handles
        // and uses the left handle lists after checking both lengths. Uninitialized
        // remap entries have no portable value and cannot establish equality.
        let reserved = other.slice_pool.first_added_index();
        let handles_match = |left: &[Handle], right: &[Handle]| {
            left.len() == right.len() && left.iter().all(|handle| handle.index() < reserved)
        };
        let mapped = |index: isize| (index >= 0 && (index as usize) < reserved).then_some(index);
        handles_match(&self.sources, &other.sources)
            && handles_match(&self.sources_content, &other.sources_content)
            && handles_match(&self.names, &other.names)
            && self.line_entries.len() == other.line_entries.len()
            && self
                .line_entries
                .iter()
                .zip(&other.line_entries)
                .all(|(left, right)| {
                    left.generated_column == right.generated_column
                        && left.source_line == right.source_line
                        && left.source_column == right.source_column
                        && Some(left.source_file_index) == mapped(right.source_file_index)
                        && Some(left.name_index) == mapped(right.name_index)
                })
    }
}
