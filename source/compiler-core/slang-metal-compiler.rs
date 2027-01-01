// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-metal-compiler.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    artifact_desc_util::{ArtifactDesc, ArtifactPayload},
    artifact_impl::{Artifact, ArtifactInterface, ArtifactKeep},
    blob::StringBlob,
    command_line::{CommandLine, ExecutableLocation},
    downstream_compiler::{
        Compiler, DownstreamCompileOptions, DownstreamCompiler, DownstreamCompilerBase,
    },
    downstream_compiler_set::DownstreamCompilerSet,
    gcc_compiler_util::{create_compiler, require_file},
    include_system::{OK, SlangResult},
    process_util::{ExecuteResult, execute},
};

pub struct MetalDownstreamCompiler {
    inner: Compiler,
    executable_path: Vec<u8>,
}
impl DownstreamCompiler for MetalDownstreamCompiler {
    fn is_file_based(&self) -> bool {
        true
    }
    unsafe fn compile(
        &self,
        options: *const DownstreamCompileOptions<'_>,
        out: *mut *mut ArtifactInterface,
    ) -> SlangResult {
        let p = self.inner.get();
        unsafe { ((*(*p).vtable).compile)(p.cast(), options, out) }
    }
    fn can_convert(&self, from: &ArtifactDesc, to: &ArtifactDesc) -> bool {
        to.is_disassembly_of(*from) && from.payload == ArtifactPayload::MetalAIR
    }
    unsafe fn convert(
        &self,
        from: *mut ArtifactInterface,
        to: &ArtifactDesc,
        out: *mut *mut ArtifactInterface,
    ) -> SlangResult {
        let mut line = CommandLine::default();
        line.set_executable_location(ExecutableLocation::in_directory(
            &self.executable_path,
            b"metal-objdump",
        ));
        line.add_arg(b"--disassemble".to_vec());
        let file = match unsafe { require_file(from, ArtifactKeep::No) } {
            Ok(file) => file,
            Err(status) => return status,
        };
        line.add_arg(file.path().unwrap().to_bytes().to_vec());
        let mut execution = ExecuteResult::default();
        let status = execute(&line, &mut execution);
        if status < 0 {
            return status;
        }
        let mut artifact = Artifact::new(*to);
        artifact.add_blob(StringBlob::create(execution.standard_output.bytes()));
        unsafe { out.write(artifact.detach()) };
        OK
    }
}
fn toolchain(path: &[u8]) -> (Vec<u8>, ExecutableLocation) {
    #[cfg(windows)]
    if path.is_empty() {
        let mut variable = Vec::new();
        if crate::platform::environment_variable(b"PATH", &mut variable) >= 0 {
            for dir in crate::string_util::split(&variable, b';') {
                if !dir.is_empty()
                    && crate::io::file_exists(&crate::io::combine_path(dir, b"metal.exe"))
                {
                    return (
                        dir.to_vec(),
                        ExecutableLocation::in_directory(dir, b"metal"),
                    );
                }
            }
        }
    }
    #[cfg(target_vendor = "apple")]
    if path.is_empty() {
        let mut line = CommandLine::default();
        line.set_executable_location(ExecutableLocation::inferred(b"xcrun"));
        for arg in [b"--sdk".as_slice(), b"macosx", b"--find", b"metal"] {
            line.add_arg(arg.to_vec());
        }
        let mut execution = ExecuteResult::default();
        if execute(&line, &mut execution) >= 0 {
            let path = execution.standard_output.trim();
            return (
                crate::io::path_parent(path.bytes()).to_vec(),
                ExecutableLocation::new(
                    crate::command_line::ExecutableLocationKind::Path,
                    path.bytes().to_vec(),
                ),
            );
        }
    }
    (
        path.to_vec(),
        ExecutableLocation::in_directory(path, b"metal"),
    )
}
pub fn locate_compilers(path: &[u8], set: &mut DownstreamCompilerSet) -> SlangResult {
    let (executable_path, exe) = toolchain(path);
    let inner = match create_compiler(&exe) {
        Ok(c) => c,
        Err(status) => return status,
    };
    let compiler = DownstreamCompilerBase::create(
        inner.desc(),
        MetalDownstreamCompiler {
            inner,
            executable_path,
        },
    );
    set.add_compiler(&compiler);
    OK
}
