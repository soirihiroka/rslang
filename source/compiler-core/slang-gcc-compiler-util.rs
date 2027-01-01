// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/compiler-core/slang-gcc-compiler-util.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    artifact_associated_impl::{ArtifactDiagnostic, DiagnosticStore, Location, Severity, Stage},
    artifact_desc_util::{ArtifactDesc, ArtifactKind, ArtifactPayload},
    artifact_diagnostic_util::severity_text,
    artifact_impl::{Artifact, ArtifactInterface, ArtifactKeep, ArtifactSlice},
    artifact_representation_impl::{OsFileArtifactRepresentation, OsFileKind},
    artifact_util::member_result,
    command_line::{CommandLine, ExecutableLocation},
    downstream_compiler::{
        CommandLineDownstreamCompiler, CommandLineTool, CompileProducts, Compiler, Diagnostics,
        DownstreamCompileOptions as Options, DownstreamCompilerDesc, FileRepresentation,
        FloatingPointMode, PassThrough, add_file, flag, product_flag,
    },
    downstream_compiler_set::DownstreamCompilerSet,
    include_system::{FAIL, OK, SlangResult},
    io::{path_extension, path_parent},
    platform::{self, PlatformFamily, PlatformKind},
    process_util::{ExecuteResult, execute},
    profile::SourceLanguage,
    slang_string::UnownedStringSlice,
    slice_allocator::SliceAllocator,
    source_loc::c_string_prefix,
    string_slice_pool::{StringSlicePool, Style},
    string_util::{lines, parse_int, split},
    type_text_util::compile_target as target,
};
use std::{io::Write, sync::OnceLock};

fn trim(bytes: &[u8]) -> &[u8] {
    UnownedStringSlice::from(bytes).trim().bytes()
}
fn contains(bytes: &[u8], key: &[u8]) -> bool {
    UnownedStringSlice::from(bytes).index_of(key).is_some()
}

pub fn parse_version(text: &[u8], prefix: &[u8], desc: &mut DownstreamCompilerDesc) -> SlangResult {
    for line in lines(text) {
        let Some(index) = UnownedStringSlice::from(line).index_of(prefix) else {
            continue;
        };
        let rest = trim(&line[index + prefix.len()..]);
        let mut dots = 0;
        let end = rest
            .iter()
            .position(|&b| {
                if b == b'.' {
                    dots += 1;
                    dots > 2
                } else {
                    !b.is_ascii_digit()
                }
            })
            .unwrap_or(rest.len());
        let mut parts = [0; 3];
        let mut len = 0;
        for field in split(&rest[..end], b'.') {
            let Some(value) = parse_int(field) else {
                return FAIL;
            };
            parts[len] = value as i32;
            len += 1;
        }
        if len < 2 {
            return FAIL;
        }
        desc.version.set(parts[0], parts[1], 0);
        return OK;
    }
    FAIL
}

pub fn calc_version(exe: &ExecutableLocation, desc: &mut DownstreamCompilerDesc) -> SlangResult {
    let mut line = CommandLine::default();
    line.set_executable_location(exe.clone());
    line.add_arg(b"-v".to_vec());
    let mut result = ExecuteResult::default();
    let status = execute(&line, &mut result);
    if status < 0 {
        return status;
    }
    for (prefix, kind) in [
        (b"clang version".as_slice(), PassThrough::CLANG),
        (b"gcc version", PassThrough::GCC),
        (b"Apple LLVM version", PassThrough::CLANG),
        (b"Apple metal version", PassThrough::METAL),
    ] {
        desc.kind = kind;
        if parse_version(result.standard_error.bytes(), prefix, desc) >= 0 {
            return OK;
        }
    }
    FAIL
}

fn severity(field: &[u8]) -> Option<Severity> {
    match trim(field) {
        b"error" | b"fatal error" => Some(Severity::Error),
        b"warning" => Some(Severity::Warning),
        b"info" | b"note" => Some(Severity::Info),
        _ => None,
    }
}
#[derive(PartialEq, Eq)]
enum LineKind {
    Start,
    Single,
}
fn parse_line<'a>(
    a: &'a SliceAllocator,
    line: &[u8],
) -> Option<(LineKind, ArtifactDiagnostic<'a>)> {
    use LineKind::{Single, Start};
    let mut fields: Vec<_> = split(line, b':').collect();
    if fields.len() > 1 && matches!(fields[0],[c] if c.is_ascii_alphabetic()) {
        // This parser recognizes an unpadded drive prefix only.
        fields[0] = &line[..fields[1].len() + 2];
        fields.remove(1);
    }
    let tail = |i: usize| {
        let field: &[u8] = fields[i];
        let last = *fields.last().unwrap();
        let start = field.as_ptr().addr() - line.as_ptr().addr();
        let end = last.as_ptr().addr() - line.as_ptr().addr() + last.len();
        &line[start..end]
    };
    let diag = |kind, stage, severity, path: &[u8], row, column, text: &[u8]| {
        Some((
            kind,
            ArtifactDiagnostic {
                stage,
                severity,
                file_path: a.allocate(path),
                location: Location { line: row, column },
                text: a.allocate(text),
                ..Default::default()
            },
        ))
    };
    let undefined = |text: &[u8]| contains(text, b"undefined reference");
    // Keep the pattern priority from s_gccPatterns. Some linker formats
    // also satisfy the more general file and source diagnostic patterns.
    match fields.as_slice() {
        [tool, file, row, section, msg, ..]
            if trim(tool).starts_with(b"ld")
                && (undefined(msg) || trim(section).starts_with(b"(")) =>
        {
            diag(
                Single,
                Stage::Link,
                Severity::Error,
                file,
                parse_int(row).unwrap_or(0),
                0,
                tail(4),
            )
        }
        [tool, level, _, ..] if trim(tool) == b"mold" && severity(level).is_some() => {
            diag(Start, Stage::Link, severity(level)?, b"", 0, 0, tail(2))
        }
        [tool, file, kind, msg]
            if (trim(tool).starts_with(b"gcc") || trim(tool).starts_with(b"g++"))
                && contains(trim(kind), b"link") =>
        {
            diag(
                Single,
                Stage::Link,
                Severity::Error,
                trim(file),
                0,
                0,
                trim(msg),
            )
        }
        [object, file, _, msg]
            if matches!(
                path_extension(object).map(c_string_prefix),
                Some(b"o" | b"obj")
            ) =>
        {
            diag(Start, Stage::Link, Severity::Error, file, 0, 0, msg)
        }
        [file, row, _, msg] if undefined(msg) => diag(
            Single,
            Stage::Link,
            Severity::Error,
            file,
            parse_int(trim(row))?,
            0,
            msg,
        ),
        [file, row, msg] if undefined(msg) && parse_int(trim(row)).is_some() => diag(
            Single,
            Stage::Link,
            Severity::Error,
            file,
            parse_int(trim(row))?,
            0,
            trim(msg),
        ),
        [file, section, msg] if trim(section).starts_with(b"(.text") => diag(
            Single,
            if undefined(msg) {
                Stage::Link
            } else {
                Stage::Compile
            },
            Severity::Error,
            file,
            0,
            0,
            trim(msg),
        ),
        [tool, level, msg] => {
            let command = trim(tool);
            if !command.starts_with(b"clang")
                && !command.starts_with(b"Clang")
                && !command.starts_with(b"metal")
                && !matches!(command, b"gcc" | b"g++")
            {
                return None;
            }
            let msg = trim(msg);
            let stage =
                if msg.starts_with(b"linker command failed") || msg.starts_with(b"ld returned") {
                    Stage::Link
                } else {
                    Stage::Compile
                };
            diag(Start, stage, severity(level)?, b"", 0, 0, msg)
        }
        [tool, msg] if trim(tool) == b"ld" => {
            diag(Start, Stage::Link, Severity::Info, b"", 0, 0, trim(msg))
        }
        [file, row, column, level, _, ..] => diag(
            Start,
            Stage::Compile,
            severity(level)?,
            file,
            parse_int(row)?,
            parse_int(column)?,
            tail(4),
        ),
        [level, msg] => diag(
            Single,
            Stage::Compile,
            severity(level)?,
            b"",
            0,
            0,
            trim(msg),
        ),
        _ => None,
    }
}

fn debug_enabled() -> bool {
    static DEBUG: OnceLock<bool> = OnceLock::new();
    *DEBUG.get_or_init(|| {
        let mut value = Vec::new();
        platform::environment_variable(b"SLANG_GCC_PARSER_DEBUG", &mut value) >= 0
            && matches!(value.as_slice(), b"1" | b"true" | b"TRUE")
    })
}

fn debug_summary(rows: &[ArtifactDiagnostic<'_>]) -> std::io::Result<()> {
    let mut err = std::io::stderr().lock();
    writeln!(err, "=== Parsed Diagnostics Summary ===")?;
    writeln!(err, "Total diagnostics: {}", rows.len() as i32)?;
    for (i, d) in rows.iter().enumerate() {
        let stage = if d.stage == Stage::Compile {
            "Compile"
        } else {
            "Link"
        };
        write!(err, "[{i}] {stage} ")?;
        err.write_all(severity_text(d.severity))?;
        err.write_all(b": ")?;
        err.write_all(c_string_prefix(d.file_path.bytes()))?;
        if d.location.line > 0 {
            write!(err, ":{}", d.location.line as i32)?;
            if d.location.column > 0 {
                write!(err, ":{}", d.location.column as i32)?;
            }
        }
        err.write_all(b": ")?;
        err.write_all(c_string_prefix(d.text.bytes()))?;
        err.write_all(b"\n")?;
    }
    writeln!(err, "=== End Parsed Diagnostics ===\n")
}

pub fn parse_output(result: &ExecuteResult, diagnostics: &mut Diagnostics) -> SlangResult {
    let p = diagnostics.get();
    assert!(!p.is_null());
    let vt = unsafe { &*(*p).vtable };
    let stderr = result.standard_error.bytes();
    let raw = ArtifactSlice {
        data: stderr.as_ptr(),
        count: stderr.len() as isize,
    };
    unsafe {
        (vt.reset)(p.cast());
        (vt.set_raw)(p.cast(), &raw);
    }
    if debug_enabled() {
        let mut err = std::io::stderr().lock();
        let _ = err.write_all(b"\n=== GCC/Clang Compiler Output (stderr) ===\n");
        let _ = err.write_all(c_string_prefix(stderr));
        let _ = err.write_all(b"=== End Compiler Output ===\n\n=== Parsing Diagnostics ===\n");
    }
    let a = SliceAllocator::default();
    let mut work = Vec::new();
    let mut continuation = false;
    for line in lines(stderr) {
        if let Some((kind, row)) = parse_line(&a, line) {
            continuation = kind == LineKind::Start;
            work.push(row);
        } else if continuation && let Some(last) = work.last_mut() {
            let bytes = [last.text.bytes(), b"\n", line].concat();
            last.text = a.allocate(&bytes);
        }
    }
    for d in &work {
        diagnostics.add(*d);
    }
    if debug_enabled() {
        let _ = debug_summary(&work);
    }
    if unsafe { (vt.has_of_at_least_severity)(p.cast(), Severity::Error) }
        || result.result_code != 0
    {
        unsafe { (vt.set_result)(p.cast(), FAIL) };
    }
    OK
}

fn module_path(o: &Options<'_>) -> Result<Vec<u8>, SlangResult> {
    let mut path = Vec::new();
    let status =
        ArtifactDesc::for_compile_target(o.target_type).calc_path(o.module_path.bytes(), &mut path);
    if status < 0 { Err(status) } else { Ok(path) }
}

pub fn calc_compile_products(
    o: &Options<'_>,
    flags: u32,
    lock: &FileRepresentation,
    products: &mut CompileProducts,
) -> SlangResult {
    assert!(!o.module_path.bytes().is_empty());
    products.clear();
    if flags & product_flag::EXECUTION != 0 {
        let path = match module_path(o) {
            Ok(v) => v,
            Err(status) => return status,
        };
        let rep = OsFileArtifactRepresentation::create(OsFileKind::OWNED, &path, lock);
        let product = Artifact::new(ArtifactDesc::for_compile_target(o.target_type));
        add_file(&product, &rep);
        products.push(product);
    }
    OK
}

/// # Safety
/// The artifact must remain live through the call.
pub(crate) unsafe fn require_file(
    raw: *mut ArtifactInterface,
    keep: ArtifactKeep,
) -> Result<FileRepresentation, i32> {
    let mut file = FileRepresentation::default();
    let status =
        unsafe { ((*(*raw).vtable).require_file)(raw.cast(), keep, file.write_ref().cast()) };
    if status < 0 { Err(status) } else { Ok(file) }
}
unsafe fn items<T>(values: &ArtifactSlice<T>) -> &[T] {
    if values.count <= 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(values.data, values.count as usize) }
    }
}

/// # Safety
/// The option slices, strings and their referenced artifacts must be
/// initialized and live until the argument calculation completes.
pub unsafe fn calc_args(o: &Options<'_>, cmd: &mut CommandLine) -> SlangResult {
    assert!(!o.module_path.bytes().is_empty());
    let kind = if o.platform == PlatformKind::Unknown as u8 {
        platform::platform_kind() as u8
    } else {
        o.platform
    };
    let family = |f: PlatformFamily| f.flags() & 1u32.checked_shl(kind as u32).unwrap_or(0) != 0;
    let target = ArtifactDesc::for_compile_target(o.target_type);
    let cpp = o.source_language == SourceLanguage::CPP as i32;
    if cpp {
        cmd.add_arg(b"-fvisibility=hidden".to_vec());
        cmd.add_arg(b"-std=c++17".to_vec());
    }
    if target.payload == ArtifactPayload::MetalAIR {
        let v = o.metal_language_version;
        if v.is_set() {
            cmd.add_arg(format!("-std=metal{}.{}", v.major, v.minor).into_bytes());
        } else {
            cmd.add_arg(b"-std=metal3.1".to_vec());
        }
        if o.flags & flag::ENABLE_LOGGING != 0 {
            cmd.add_arg(b"-fmetal-enable-logging".to_vec());
        }
    }
    cmd.add_arg(b"-fno-strict-aliasing".to_vec());
    #[cfg(target_arch = "x86")]
    cmd.add_arg(b"-m32".to_vec());
    if let Some(arg) = [b"-O0", b"-Os", b"-O2", b"-O3"].get(o.optimization_level.0 as usize) {
        cmd.add_arg(arg.to_vec());
    }
    if let Some(arg) = [b"-g0", b"-g1", b"-g2", b"-g3"].get(o.debug_info_type.0 as usize) {
        cmd.add_arg(arg.to_vec());
    }
    if o.flags & flag::VERBOSE != 0 {
        cmd.add_arg(b"-v".to_vec());
    }
    match o.floating_point_mode {
        FloatingPointMode::PRECISE => {
            cmd.add_arg(b"-ffp-contract=off".to_vec());
            cmd.add_arg(b"-fno-fast-math".to_vec());
        }
        FloatingPointMode::FAST => cmd.add_arg(b"-ffast-math".to_vec()),
        _ => {}
    }
    let path = match module_path(o) {
        Ok(v) => v,
        Err(status) => return status,
    };
    cmd.add_arg(b"-o".to_vec());
    cmd.add_arg(path);
    match o.target_type {
        target::SHADER_SHARED_LIBRARY | target::HOST_SHARED_LIBRARY => {
            cmd.add_arg(b"-shared".to_vec());
            if family(PlatformFamily::Unix) {
                cmd.add_arg(b"-fPIC".to_vec());
            }
        }
        target::HOST_EXECUTABLE => cmd.add_arg(b"-rdynamic".to_vec()),
        target::OBJECT_CODE => cmd.add_arg(b"-c".to_vec()),
        _ => {}
    }
    for define in unsafe { items(&o.defines) } {
        let mut arg = b"-D".to_vec();
        arg.extend_from_slice(c_string_prefix(define.name_with_sig.bytes()));
        if !define.value.bytes().is_empty() {
            arg.push(b'=');
            arg.extend_from_slice(define.value.bytes());
        }
        cmd.add_arg(arg);
    }
    for path in unsafe { items(&o.include_paths) } {
        cmd.add_arg(b"-I".to_vec());
        cmd.add_arg(path.bytes().to_vec());
    }
    if o.target_type == target::SHADER_SHARED_LIBRARY && !family(PlatformFamily::Apple) {
        cmd.add_arg(b"-Wl,--no-undefined".to_vec());
    }
    for &source in unsafe { items(&o.source_artifacts) } {
        let file = match unsafe { require_file(source, ArtifactKeep::Yes) } {
            Ok(v) => v,
            Err(status) => return status,
        };
        cmd.add_arg(file.path().unwrap().to_bytes().to_vec());
    }
    if o.library_paths.count != 0 && o.target_type == target::HOST_EXECUTABLE {
        cmd.add_arg(if family(PlatformFamily::Apple) {
            b"-Wl,-rpath,@loader_path,-rpath,@loader_path/../lib".to_vec()
        } else {
            b"-Wl,-rpath,$ORIGIN,-rpath,$ORIGIN/../lib".to_vec()
        });
    }
    let mut paths = StringSlicePool::new(Style::Default);
    for path in unsafe { items(&o.library_paths) } {
        // The native pool takes the const char* overload for these paths.
        paths.add(c_string_prefix(path.bytes()));
    }
    for &p in unsafe { items(&o.libraries) } {
        let read_desc = || unsafe { member_result(p.cast(), (*(*p).vtable).get_desc) };
        let desc = read_desc();
        if desc.is_cpu_binary() && desc.kind == ArtifactKind::Library {
            let file = match unsafe { require_file(p, ArtifactKeep::Yes) } {
                Ok(v) => v,
                Err(status) => return status,
            };
            let path = file.path().unwrap().to_bytes();
            paths.add(path_parent(path));
            cmd.add_prefix_path_arg(b"-l", read_desc().base_name_from_path(path), None);
        }
    }
    if cpp && !family(PlatformFamily::Windows) {
        cmd.add_arg(b"-lstdc++".to_vec());
        cmd.add_arg(b"-lm".to_vec());
    }
    for path in paths.added() {
        cmd.add_arg(b"-L".to_vec());
        cmd.add_arg(path.to_vec());
        cmd.add_arg(b"-F".to_vec());
        cmd.add_arg(path.to_vec());
    }
    for arg in unsafe { items(&o.compiler_specific_arguments) } {
        cmd.add_arg(c_string_prefix(arg.bytes()).to_vec());
    }
    OK
}

pub struct GccDownstreamCompiler;
impl CommandLineTool for GccDownstreamCompiler {
    unsafe fn calc_args(&self, options: &Options<'_>, line: &mut CommandLine) -> SlangResult {
        unsafe { calc_args(options, line) }
    }
    unsafe fn calc_compile_products(
        &self,
        options: &Options<'_>,
        flags: u32,
        lock: &FileRepresentation,
        products: &mut CompileProducts,
    ) -> SlangResult {
        calc_compile_products(options, flags, lock, products)
    }
    fn parse_output(
        &self,
        execution: &ExecuteResult,
        diagnostics: &mut Diagnostics,
    ) -> SlangResult {
        parse_output(execution, diagnostics)
    }
}
pub fn create_compiler(exe: &ExecutableLocation) -> Result<Compiler, SlangResult> {
    let mut desc = DownstreamCompilerDesc::default();
    let status = calc_version(exe, &mut desc);
    if status < 0 {
        return Err(status);
    }
    let mut line = CommandLine::default();
    line.set_executable_location(exe.clone());
    Ok(CommandLineDownstreamCompiler::create(
        desc,
        line,
        GccDownstreamCompiler,
    ))
}
pub fn locate_gcc_compilers(path: &[u8], set: &mut DownstreamCompilerSet) -> SlangResult {
    if let Ok(compiler) = create_compiler(&ExecutableLocation::in_directory(path, b"g++"))
        && compiler.desc().version.major >= 9
    {
        set.add_compiler(&compiler);
    }
    OK
}
pub fn locate_clang_compilers(path: &[u8], set: &mut DownstreamCompilerSet) -> SlangResult {
    if let Ok(compiler) = create_compiler(&ExecutableLocation::in_directory(path, b"clang++")) {
        set.add_compiler(&compiler);
    }
    OK
}
