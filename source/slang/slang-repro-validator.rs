// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/slang-repro-validator.{h,cpp}
// and the wire records in source/slang/slang-repro.h
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use std::collections::HashSet;

use crate::{
    file_system::CompressedResult,
    include_system::PathType,
    offset_container::{Offset32Array, Offset32Ptr, OffsetString, START_OFFSET},
};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FileState {
    pub unique_identity: Offset32Ptr<OffsetString>,
    pub contents: Offset32Ptr<OffsetString>,
    pub canonical_path: Offset32Ptr<OffsetString>,
    pub found_path: Offset32Ptr<OffsetString>,
    pub unique_name: Offset32Ptr<OffsetString>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct PathInfoState {
    pub path_type: u32,
    pub load_file_result: u8,
    pub get_path_type_result: u8,
    pub get_canonical_path_result: u8,
    pub(crate) padding: u8,
    pub file: Offset32Ptr<FileState>,
}

impl Default for PathInfoState {
    fn default() -> Self {
        Self {
            path_type: PathType::File as u32,
            load_file_result: 0,
            get_path_type_result: 0,
            get_canonical_path_result: 0,
            padding: 0,
            file: Offset32Ptr::default(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PathAndPathInfo {
    pub path: Offset32Ptr<OffsetString>,
    pub path_info: Offset32Ptr<PathInfoState>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct OutputState {
    pub entry_point_index: i32,
    pub output_path: Offset32Ptr<OffsetString>,
}

// The native Profile embeds its native List rather than an offset array. The
// old format stores list metadata inline. Keep it as integers so reading a
// disk record never constructs or follows a process-local pointer.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ProfileState {
    pub capability_buffer: usize,
    pub capability_capacity: isize,
    pub capability_count: isize,
    pub raw: u32,
    pub(crate) padding: [u8; align_of::<usize>() - size_of::<u32>()],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TargetRequestState {
    pub profile: ProfileState,
    pub target: i32,
    pub target_flags: u32,
    pub floating_point_mode: u32,
    pub output_states: Offset32Array<OutputState>,
    pub(crate) padding: [u8; align_of::<usize>() - size_of::<u32>()],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct StringPair {
    pub first: Offset32Ptr<OffsetString>,
    pub second: Offset32Ptr<OffsetString>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SourceFileState {
    pub path_type: u8,
    pub(crate) padding: [u8; 3],
    pub found_path: Offset32Ptr<OffsetString>,
    pub file: Offset32Ptr<FileState>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TranslationUnitRequestState {
    pub language: i32,
    pub source_language_explicitly_requested: i32,
    pub module_name: Offset32Ptr<OffsetString>,
    pub preprocessor_definitions: Offset32Array<StringPair>,
    pub source_files: Offset32Array<Offset32Ptr<SourceFileState>>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct EntryPointState {
    pub name: Offset32Ptr<OffsetString>,
    pub(crate) before_profile: [u8; align_of::<usize>() - size_of::<u32>()],
    pub profile: ProfileState,
    pub translation_unit_index: u32,
    pub specialization_arg_strings: Offset32Array<Offset32Ptr<OffsetString>>,
    pub(crate) padding: [u8; align_of::<usize>() - size_of::<u32>()],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RequestState {
    pub files: Offset32Array<Offset32Ptr<FileState>>,
    pub source_files: Offset32Array<Offset32Ptr<SourceFileState>>,
    pub compile_flags: u32,
    pub should_dump_intermediates: u8,
    pub(crate) before_line_directive_mode: [u8; 3],
    pub line_directive_mode: u32,
    pub target_requests: Offset32Array<TargetRequestState>,
    pub debug_info_level: u32,
    pub optimization_level: u32,
    pub container_format: i32,
    pub pass_through_mode: i32,
    pub legacy_allow_glsl_input: u8,
    pub(crate) before_search_paths: [u8; 3],
    pub search_paths: Offset32Array<Offset32Ptr<OffsetString>>,
    pub preprocessor_definitions: Offset32Array<StringPair>,
    pub use_unknown_image_format_as_default: u8,
    pub obfuscate_code: u8,
    pub(crate) before_path_info: [u8; 2],
    pub path_info_map: Offset32Array<PathAndPathInfo>,
    pub translation_units: Offset32Array<TranslationUnitRequestState>,
    pub entry_points: Offset32Array<EntryPointState>,
    pub default_matrix_layout_mode: u32,
    pub are_hlsl_methods_mutating_by_default: u8,
    pub(crate) padding: [u8; 3],
}

// Only records with valid representations for every bit pattern can be read
// directly out of the serialized byte buffer.
unsafe trait Wire: Copy + 'static {}

unsafe impl<T: 'static> Wire for Offset32Ptr<T> {}
unsafe impl Wire for EntryPointState {}
unsafe impl Wire for FileState {}
unsafe impl Wire for OutputState {}
unsafe impl Wire for PathAndPathInfo {}
unsafe impl Wire for PathInfoState {}
unsafe impl Wire for RequestState {}
unsafe impl Wire for SourceFileState {}
unsafe impl Wire for StringPair {}
unsafe impl Wire for TargetRequestState {}
unsafe impl Wire for TranslationUnitRequestState {}

struct Validator<'a> {
    bytes: &'a [u8],
    seen_files: HashSet<u32>,
    seen_paths: HashSet<&'a [u8]>,
    seen_identities: HashSet<&'a [u8]>,
}

impl<'a> Validator<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            seen_files: HashSet::new(),
            seen_paths: HashSet::new(),
            seen_identities: HashSet::new(),
        }
    }

    fn range(&self, offset: u32, size: usize, alignment: usize) -> Option<&'a [u8]> {
        let offset = offset as usize;
        if offset == 0 || offset % alignment != 0 {
            return None;
        }
        self.bytes.get(offset..offset.checked_add(size)?)
    }

    fn record<T: Wire>(&self, pointer: Offset32Ptr<T>) -> Option<T> {
        let bytes = self.range(pointer.raw(), size_of::<T>(), align_of::<T>())?;
        // The serialized offset is aligned, but an input &[u8] can start at
        // any address. Its bytes are copied without assuming base alignment.
        Some(unsafe { bytes.as_ptr().cast::<T>().read_unaligned() })
    }

    fn array<T: Wire>(
        &self,
        records: Offset32Array<T>,
    ) -> Option<impl Iterator<Item = T> + 'a + use<'a, T>> {
        let data = if records.is_empty() {
            &[][..]
        } else {
            self.range(
                records.begin().raw(),
                size_of::<T>().checked_mul(records.len() as usize)?,
                align_of::<T>(),
            )?
        };
        Some(
            data.chunks_exact(size_of::<T>())
                .map(|bytes| unsafe { bytes.as_ptr().cast::<T>().read_unaligned() }),
        )
    }

    fn string(&self, ptr: Offset32Ptr<OffsetString>) -> Option<&'a [u8]> {
        if ptr.is_null() {
            return None;
        }
        let unbounded = self.bytes.get(ptr.raw() as usize..)?;
        let (length, content) = OffsetString::decode_size(unbounded)?;
        (content.get(length) == Some(&0)).then(|| &content[..length])
    }

    fn optional_string_is_valid(&self, ptr: Offset32Ptr<OffsetString>) -> bool {
        ptr.is_null() || self.string(ptr).is_some()
    }

    fn strings_are_valid(
        &self,
        array: Offset32Array<Offset32Ptr<OffsetString>>,
        required: bool,
    ) -> bool {
        self.array(array).is_some_and(|mut strings| {
            strings.all(|ptr| (!required || !ptr.is_null()) && self.optional_string_is_valid(ptr))
        })
    }

    fn pairs_are_valid(&self, array: Offset32Array<StringPair>) -> bool {
        self.array(array).is_some_and(|mut pairs| {
            pairs
                .all(|pair| self.string(pair.first).is_some() && self.string(pair.second).is_some())
        })
    }

    fn file_is_valid(&mut self, ptr: Offset32Ptr<FileState>, required: bool) -> bool {
        if ptr.is_null() {
            return !required;
        }
        if self.seen_files.contains(&ptr.raw()) {
            return true;
        }
        let Some(file) = self.record(ptr) else {
            return false;
        };
        if ![file.contents, file.canonical_path, file.found_path]
            .into_iter()
            .all(|value| self.optional_string_is_valid(value))
            || self.string(file.unique_name).is_none()
        {
            return false;
        }
        if !file.unique_identity.is_null() {
            let Some(identity) = self.string(file.unique_identity) else {
                return false;
            };
            if identity.is_empty() || !self.seen_identities.insert(identity) {
                return false;
            }
        }
        self.seen_files.insert(ptr.raw());
        true
    }

    fn files_are_valid(&mut self, array: Offset32Array<Offset32Ptr<FileState>>) -> bool {
        self.array(array)
            .is_some_and(|mut files| files.all(|ptr| self.file_is_valid(ptr, true)))
    }

    fn source_files_are_valid(
        &mut self,
        array: Offset32Array<Offset32Ptr<SourceFileState>>,
    ) -> bool {
        self.array(array).is_some_and(|mut sources| {
            sources.all(|ptr| {
                let Some(source) = self.record(ptr) else {
                    return false;
                };
                let Some(file) = self.record(source.file) else {
                    return false;
                };
                !file.contents.is_null()
                    && self.optional_string_is_valid(source.found_path)
                    && self.file_is_valid(source.file, true)
            })
        })
    }

    fn path_info_is_valid(&mut self, ptr: Offset32Ptr<PathInfoState>) -> bool {
        ptr.is_null()
            || self.record(ptr).is_some_and(|info| {
                (info.path_type == PathType::Directory as u32
                    || info.path_type == PathType::File as u32)
                    && info.load_file_result < CompressedResult::CountOf as u8
                    && info.get_path_type_result < CompressedResult::CountOf as u8
                    && info.get_canonical_path_result < CompressedResult::CountOf as u8
                    && self.file_is_valid(info.file, false)
            })
    }

    fn paths_are_valid(&mut self, array: Offset32Array<PathAndPathInfo>) -> bool {
        self.array(array).is_some_and(|mut paths| {
            paths.all(|entry| {
                let Some(path) = self.string(entry.path) else {
                    return false;
                };
                self.seen_paths.insert(path) && self.path_info_is_valid(entry.path_info)
            })
        })
    }

    fn targets_are_valid(
        &self,
        array: Offset32Array<TargetRequestState>,
        entry_count: u32,
    ) -> bool {
        self.array(array).is_some_and(|mut targets| {
            targets.all(|target| {
                self.array::<OutputState>(target.output_states)
                    .is_some_and(|mut outputs| {
                        outputs.all(|output| {
                            output.entry_point_index >= 0
                                && (output.entry_point_index as u32) < entry_count
                                && self.optional_string_is_valid(output.output_path)
                        })
                    })
            })
        })
    }

    fn translation_units_are_valid(
        &mut self,
        array: Offset32Array<TranslationUnitRequestState>,
    ) -> bool {
        self.array(array).is_some_and(|mut units| {
            units.all(|unit| {
                self.optional_string_is_valid(unit.module_name)
                    && self.pairs_are_valid(unit.preprocessor_definitions)
                    && self.source_files_are_valid(unit.source_files)
            })
        })
    }

    fn entry_points_are_valid(
        &self,
        array: Offset32Array<EntryPointState>,
        unit_count: u32,
    ) -> bool {
        self.array(array).is_some_and(|mut entries| {
            entries.all(|entry| {
                entry.translation_unit_index < unit_count
                    && self.optional_string_is_valid(entry.name)
                    && self.strings_are_valid(entry.specialization_arg_strings, false)
            })
        })
    }

    fn validate(mut self) -> bool {
        let Some(request) = self.record::<RequestState>(Offset32Ptr::from_raw(START_OFFSET)) else {
            return false;
        };
        self.files_are_valid(request.files)
            && self.source_files_are_valid(request.source_files)
            && self.targets_are_valid(request.target_requests, request.entry_points.len())
            && self.strings_are_valid(request.search_paths, true)
            && self.pairs_are_valid(request.preprocessor_definitions)
            && self.paths_are_valid(request.path_info_map)
            && self.translation_units_are_valid(request.translation_units)
            && self.entry_points_are_valid(request.entry_points, request.translation_units.len())
    }
}

/// Validates the RIFF-unwrapped repro bytes before reconstructing a request.
#[must_use]
pub fn is_repro_state_valid(bytes: &[u8]) -> bool {
    Validator::new(bytes).validate()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_an_unaligned_empty_request_slice() {
        let size = START_OFFSET as usize + size_of::<RequestState>();
        let storage = vec![0; size + 1];
        assert!(is_repro_state_valid(&storage[1..]));
        assert!(!is_repro_state_valid(&storage[2..]));
        assert!(!is_repro_state_valid(&[]));
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires the native probe built from Slang's repro validator"]
    fn repro_layout_and_validation_match_pinned_slang() {
        use std::{
            env,
            ffi::{CString, c_void},
            mem::{self, offset_of},
            os::unix::ffi::OsStrExt,
        };

        use crate::platform::SharedLibrary;

        let path = env::var_os("RSLANG_COM_ABI_PROBE").unwrap();
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let probe = unsafe { SharedLibrary::load_platform(&path) }.unwrap();
        let layout = probe.symbol(c"getNativeReproLayout");
        let build_case = probe.symbol(c"getNativeReproValidatorCase");
        assert!(!layout.is_null() && !build_case.is_null());
        let layout: unsafe extern "C" fn(*mut usize) = unsafe { mem::transmute(layout) };
        let build_case: unsafe extern "C" fn(u32, *mut c_void, usize, *mut bool) -> usize =
            unsafe { mem::transmute(build_case) };
        let actual = [
            size_of::<RequestState>(),
            align_of::<RequestState>(),
            offset_of!(RequestState, files),
            offset_of!(RequestState, source_files),
            offset_of!(RequestState, target_requests),
            offset_of!(RequestState, search_paths),
            offset_of!(RequestState, preprocessor_definitions),
            offset_of!(RequestState, path_info_map),
            offset_of!(RequestState, translation_units),
            offset_of!(RequestState, entry_points),
            offset_of!(RequestState, are_hlsl_methods_mutating_by_default),
            size_of::<FileState>(),
            size_of::<PathInfoState>(),
            offset_of!(PathInfoState, file),
            size_of::<SourceFileState>(),
            offset_of!(SourceFileState, found_path),
            size_of::<TargetRequestState>(),
            offset_of!(TargetRequestState, output_states),
            size_of::<EntryPointState>(),
            offset_of!(EntryPointState, profile),
            offset_of!(EntryPointState, translation_unit_index),
            size_of::<TranslationUnitRequestState>(),
            offset_of!(TranslationUnitRequestState, source_files),
            size_of::<ProfileState>(),
            align_of::<ProfileState>(),
            offset_of!(ProfileState, raw),
        ];
        let mut expected = [0; 26];
        unsafe { layout(expected.as_mut_ptr()) };
        assert_eq!(actual, expected);
        for case in 0..22 {
            let mut bytes = vec![0u8; 16 * 1024 + 1];
            let mut native = false;
            let size = unsafe {
                build_case(
                    case,
                    bytes.as_mut_ptr().add(1).cast(),
                    bytes.len() - 1,
                    &mut native,
                )
            };
            assert!((1..bytes.len()).contains(&size), "fixture {case}");
            assert_eq!(
                native,
                matches!(case, 0 | 16 | 17 | 18),
                "native fixture {case}"
            );
            assert_eq!(
                is_repro_state_valid(&bytes[1..=size]),
                native,
                "fixture {case}"
            );
        }
    }
}
