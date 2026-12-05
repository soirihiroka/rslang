use std::{ffi::CString, fmt::Write as _, mem, process::Command};

use rslang::{
    artifact_desc_util::{
        ArtifactDesc, ArtifactKind as K, ArtifactPayload as P, ArtifactStyle as S,
    },
    profile::SourceLanguage,
    type_convert_util::{compile_target_from_source_language, source_language_from_target},
    type_text_util::compile_target as target,
};

fn hex(output: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
}

fn hierarchy_values(count: u8) -> impl Iterator<Item = u8> + Clone {
    (0..=count).chain([255])
}

macro_rules! append_hierarchy {
    ($output:expr, $values:expr, $kind:ty) => {
        for raw in $values.clone() {
            let value = <$kind>::from_raw(raw);
            write!($output, "{raw} {} ", value.parent().raw()).unwrap();
            hex($output, value.name());
            $output.push(' ');
            for parent in $values.clone() {
                write!(
                    $output,
                    "{}",
                    u8::from(value.is_derived_from(<$kind>::from_raw(parent)))
                )
                .unwrap();
            }
            $output.push('\n');
        }
    };
}

fn descriptor(output: &mut String, desc: ArtifactDesc) {
    let packed = desc.packed();
    write!(
        output,
        "{packed}:{}:{}:",
        u8::from(ArtifactDesc::from_packed(packed) == desc),
        desc.compile_target()
    )
    .unwrap();
    for classification in [
        desc.is_cpu_like_target(),
        desc.is_cpu_binary(),
        desc.is_gpu_usable(),
        desc.is_text(),
        desc.is_linkable(),
        desc.kind.is_binary_linkable(),
    ] {
        write!(output, "{}", u8::from(classification)).unwrap();
    }
    let parent = ArtifactDesc {
        kind: desc.kind.parent(),
        payload: desc.payload.parent(),
        style: desc.style.parent(),
        flags: desc.flags ^ 1,
    };
    let disassembly = ArtifactDesc::with_metadata(K::Assembly, desc.payload, desc);
    let other_flags = ArtifactDesc {
        flags: desc.flags ^ 1,
        ..disassembly
    };
    output.push(':');
    for classification in [
        desc.is_derived_from(parent),
        disassembly.is_disassembly_of(desc),
        desc.is_disassembly_of(disassembly),
        other_flags.is_disassembly_of(desc),
    ] {
        write!(output, "{}", u8::from(classification)).unwrap();
    }
    let mut extension = b"$".to_vec();
    write!(
        output,
        ":{}:{}:",
        desc.has_defined_name(),
        desc.append_default_extension(&mut extension)
    )
    .unwrap();
    hex(output, &extension);
    output.push(':');
    hex(output, &desc.text());
    output.push('\n');
}

fn target_rows(output: &mut String) {
    for value in -1..=target::TARGET_COUNT_OF {
        writeln!(
            output,
            "{value}:{}",
            source_language_from_target(value) as i32
        )
        .unwrap();
        match value {
            target::GLSL_VULKAN_DEPRECATED
            | target::GLSL_VULKAN_ONE_DESC_DEPRECATED
            | target::CUDA_OBJECT_CODE => {}
            0..target::TARGET_COUNT_OF => {
                descriptor(output, ArtifactDesc::for_compile_target(value))
            }
            _ => {}
        }
    }
    writeln!(output, "{}", source_language_from_target(i32::MAX) as i32).unwrap();
    for value in -1..=SourceLanguage::CountOf as i32 {
        writeln!(
            output,
            "{value}:{}:{}",
            compile_target_from_source_language(value),
            P::for_source_language(value).raw()
        )
        .unwrap();
        descriptor(output, ArtifactDesc::for_source_language(value));
    }
    writeln!(output, "{}", compile_target_from_source_language(i32::MAX)).unwrap();
}

fn extension_rows(output: &mut String) {
    for extension in [
        "",
        "hlsl",
        "HLSL",
        "fx",
        "vert",
        "mesh",
        "wgsl",
        "wgsl-spirv",
        "wgsl-spirv-asm",
        "spv",
        "spv-asm",
        "dxil",
        "dxil-asm",
        "dxbc",
        "dxbc-asm",
        "c++",
        if cfg!(windows) { "obj" } else { "o" },
        "a",
        "lib",
        "so",
        "dll",
        "dylib",
        "exe",
        "cu",
        "cuh",
        "cuobj",
        "cxx",
        "hpp",
        "ll",
        "air",
        "metallib",
        "metalar",
        "metallib-asm",
        "ptx",
        "slang-module",
        "slang-lib",
        "slang-library",
        "slang-vm",
        "zip",
        "riff",
        "riff-lz4",
        "riff-deflate",
        "riff-weird",
        "asm",
        "pdb",
        "map",
        "json",
        "unknown",
    ] {
        descriptor(output, ArtifactDesc::for_extension(extension.as_bytes()));
    }
    for path in [
        b"".as_slice(),
        b"file",
        b".hlsl",
        b"parent.dir/file",
        b"C:\\parent.dir\\file.spv",
        b"a.spv/b.glsl",
        b"aa/path.",
        b"a.sl/b",
        b"a\\.map",
        b"a/file\xff.spv",
        b"a/b/",
    ] {
        descriptor(output, ArtifactDesc::for_path(path));
    }
}

fn naming_rows(output: &mut String) {
    let descriptors = [
        ArtifactDesc::for_compile_target(target::HOST_EXECUTABLE),
        ArtifactDesc::for_compile_target(target::HOST_SHARED_LIBRARY),
        ArtifactDesc::for_compile_target(target::HLSL),
        ArtifactDesc::for_compile_target(target::TARGET_NONE),
        ArtifactDesc::for_compile_target(target::METAL_LIB_ASM),
        ArtifactDesc::new(K::Library, P::HostCPU),
        ArtifactDesc::new(K::RiffLz4Container, P::CompileResults),
        ArtifactDesc::new(K::CompileBinary, P::SlangAST),
        ArtifactDesc::with_style(K::Json, P::SourceMap, S::Obfuscated),
        ArtifactDesc::new(K::Source, P::WGSL),
    ];
    for desc in descriptors {
        for path in [
            b"".as_slice(),
            b"file",
            b".hidden",
            b"libshort.so",
            b"library.so",
            b"p.q/liba.hlsl",
            b"libdir\\libb.spv",
            b"x/x.y.z",
            b"dir/",
            b"one\\two/three\xff.slang",
            b"lib",
            b"dir/pre.hlsl\0nested/after.spv",
        ] {
            hex(output, desc.base_name_from_path(path));
            output.push(':');
            hex(output, desc.base_name_from_name(path));
            output.push(':');
            let path_prefix = path.split(|&byte| byte == 0).next().unwrap();
            let representation_path = CString::new(path_prefix).unwrap();
            hex(output, desc.base_name(Some(&representation_path)));
            let mut name = b"$".to_vec();
            let mut result_path = b"$".to_vec();
            write!(output, ":{}:", desc.calc_name(path, &mut name)).unwrap();
            hex(output, &name);
            write!(output, ":{}:", desc.calc_path(path, &mut result_path)).unwrap();
            hex(output, &result_path);
            output.push('\n');
        }
    }
}

#[test]
#[ignore = "requires the pinned Slang artifact descriptor probe built by GitHub Actions"]
fn matches_pinned_artifact_descriptors() {
    let reference = Command::new(std::env::var_os("SLANG_LEXER_PROBE").unwrap())
        .arg("artifact-descriptors")
        .output()
        .unwrap();
    assert!(
        reference.status.success(),
        "{}",
        String::from_utf8_lossy(&reference.stderr)
    );
    let reference = String::from_utf8(reference.stdout).unwrap();
    let mut output = format!(
        "{}:{}:{}{}{}{}\n",
        mem::size_of::<ArtifactDesc>(),
        mem::align_of::<ArtifactDesc>(),
        mem::offset_of!(ArtifactDesc, kind),
        mem::offset_of!(ArtifactDesc, payload),
        mem::offset_of!(ArtifactDesc, style),
        mem::offset_of!(ArtifactDesc, flags),
    );
    let kinds = hierarchy_values(K::CountOf.raw());
    let payloads = hierarchy_values(P::CountOf.raw());
    let styles = hierarchy_values(S::CountOf.raw());
    append_hierarchy!(&mut output, kinds, K);
    append_hierarchy!(&mut output, payloads, P);
    append_hierarchy!(&mut output, styles, S);
    for raw in kinds {
        let kind = K::from_raw(raw);
        let mut extension = b"$".to_vec();
        write!(
            output,
            "{raw}:{}:",
            kind.append_cpu_extension(&mut extension)
        )
        .unwrap();
        hex(&mut output, &extension);
        output.push('\n');
        for payload in payloads.clone().map(P::from_raw) {
            for style in [S::Unknown, S::Kernel, S::Host, S::from_raw(255)] {
                let desc = ArtifactDesc {
                    kind,
                    payload,
                    style,
                    flags: raw ^ payload.raw() ^ style.raw(),
                };
                descriptor(&mut output, desc);
            }
        }
    }
    target_rows(&mut output);
    extension_rows(&mut output);
    naming_rows(&mut output);

    let expected = reference.lines().collect::<Vec<_>>();
    let actual = output.lines().collect::<Vec<_>>();
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(actual, expected, "artifact descriptor row {}", index + 1);
    }
}

#[test]
#[ignore = "requires the pinned Slang artifact descriptor probe built by GitHub Actions"]
fn rejects_extensions_for_targets_without_artifact_descriptors() {
    let probe = std::env::var_os("SLANG_LEXER_PROBE").unwrap();
    let extension = if cfg!(windows) { "o" } else { "obj" };
    let native = Command::new(&probe)
        .args(["artifact-unsupported-extension", extension])
        .output()
        .unwrap();
    assert!(!native.status.success(), "native accepted {extension}");
    assert!(
        std::panic::catch_unwind(|| ArtifactDesc::for_extension(extension.as_bytes())).is_err()
    );
}
