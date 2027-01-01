// Slang test tool contracts from 3024065830519bee5e45a13599ee5a6051edd90b.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
use rslang::{
    include_system::FAIL,
    io::{executable_path, path_parent},
    platform::NOT_AVAILABLE,
    render_api_util::*,
    test_tool_util::*,
};

#[test]
fn tool_statuses_and_argument_zero() {
    assert_eq!(
        get_return_code(0x8000_4004u32 as i32),
        ToolReturnCode::InternalCompilerError
    );
    assert_eq!(
        get_return_code(0x8200_0006u32 as i32),
        ToolReturnCode::CompilationFailed
    );
    assert_eq!(get_return_code(FAIL), ToolReturnCode::Failed);
    assert_eq!(get_return_code(NOT_AVAILABLE), ToolReturnCode::Ignored);
    for code in 0..=5 {
        let status = get_return_code_from_int(code);
        assert_eq!(status as i32, code);
        assert_eq!(status.is_done(), code >= 4);
    }
    let exe = executable_path();
    for path in [
        None,
        Some(b"slang-test".as_slice()),
        Some(b"slang-test.exe"),
        Some(b""),
        Some(b"/nonexistent/dir/slang-test"),
        Some(&exe),
    ] {
        assert_eq!(get_exe_directory_path(path).unwrap(), path_parent(&exe));
    }
    assert!(has_deferred_core_module(&[b"tool", b"-load-core-module"]));
    assert!(has_deferred_core_module(&[b"-compile-core-module"]));
    assert!(!has_deferred_core_module(&[b"-load-core-module-extra"]));
}

#[test]
fn subtest_selection_preserves_exact_suffixes_and_both_exclusion_lists() {
    let file = b"file.slang";
    for (entry, expected) in [
        (b"file.slang.0".as_slice(), 0),
        (b"file.slang.60", 60),
        (b"file.slang.0006", 6),
        (b"file.slang.", -1),
        (b"file.slang.-6", -1),
        (b"file.slang.2147483647", i32::MAX),
        (b"file.slang.2147483648", -1),
        (b"file.slang.4294967296", -1),
    ] {
        assert_eq!(get_subtest_index(entry, file), expected);
    }
    assert!(entry_matches_subtest(b"file.slang.0", file, file, 0));
    assert!(!entry_matches_subtest(
        b"file.slang.6",
        file,
        b"file.slang.60",
        60
    ));
    assert!(!entry_matches_subtest(
        b"file.slang.06",
        file,
        b"file.slang.6",
        6
    ));
    let excludes: &[&[u8]] = &[b"file.slang.6"];
    let skip: &[&[u8]] = &[b"file.slang.7"];
    assert!(is_subtest_excluded(
        excludes,
        skip,
        file,
        b"file.slang.6",
        6
    ));
    assert!(is_subtest_excluded(
        excludes,
        skip,
        file,
        b"file.slang.7",
        7
    ));
    assert!(!is_subtest_excluded(
        excludes,
        skip,
        file,
        b"file.slang.60",
        60
    ));
    assert!(entry_matches_subtest(b"file", file, b"file.slang.60", 60));
}

#[test]
fn render_flags_apply_relative_edits_only_after_a_leading_operator() {
    use RenderApiType::*;
    assert_eq!(parse_api_flags(b"all-dx12", 0), Ok(ALL_OF & !D3D12.flag()));
    assert_eq!(
        parse_api_flags(b"+vk-cuda", 0x1000 | CUDA.flag()),
        Ok(0x1000 | Vulkan.flag())
    );
    assert_eq!(
        parse_api_flags(b"none+webgpu+mtl", ALL_OF),
        Ok(WebGPU.flag() | Metal.flag())
    );
    assert_eq!(find_implicit_language_render_api_type(b"glsl-cross"), D3D11);
    assert_eq!(find_api_type_by_name(b"d3d12"), D3D12);
    for bad in [
        "", " ", "vk+", "vk--cpu", "+", "DX12", "2vk", "vk,metal", "all- vk", "_", "cpu\0",
    ] {
        assert_eq!(parse_api_flags(bad.as_bytes(), ALL_OF), Err(FAIL), "{bad}");
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned native session and test tool utilities"]
fn tool_arguments_paths_and_session_preludes_match_slang() {
    use std::{env, fs, path::PathBuf};

    let tests = PathBuf::from(env::var_os("SLANG_TEST_ROOT").unwrap());
    compare_test_tools(&tests.join("diagnostics/get-string-hash-non-literal.slang"));

    // Installed headers win when both layouts are available.
    let root = env::temp_dir().join(format!("rslang-install-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    fs::create_dir(root.join("bin")).unwrap();
    let tool = root.join("bin/slang-test");
    fs::write(&tool, []).unwrap();
    for directory in ["include", "prelude"] {
        fs::create_dir(root.join(directory)).unwrap();
        for header in ["slang-cpp-prelude.h", "slang-cuda-prelude.h"] {
            fs::copy(
                tests.parent().unwrap().join("prelude").join(header),
                root.join(directory).join(header),
            )
            .unwrap();
        }
    }
    compare_test_tools(&tool);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "linux")]
fn compare_test_tools(exe: &std::path::Path) {
    use std::{env, io::Write as _, os::unix::ffi::OsStrExt, process::Command};
    let args = [
        "",
        "vk",
        "vulkan",
        "dx12",
        "d3d12",
        "dx11",
        "d3d11",
        "mtl",
        "metal",
        "cuda",
        "cpu",
        "wgpu",
        "webgpu",
        "llvm",
        "hlsl",
        "hlsl-rewrite",
        "glsl-rewrite",
        "glsl-cross",
        "slang",
        "ptx",
        "wgsl",
        "none",
        "all",
        "-all+cpu",
        "+cuda-llvm",
        "all-dx12+dx11",
        "-none",
        "vk--cpu",
        "vk++",
        "1vk",
        "Vk",
        "cpu ",
        "-compile-core-module",
        "-load-core-module",
        "-load-core-module-other",
        "tests",
        "tests/compute/foo.slang",
        "tests/compute/foo.slang.0",
        "tests/compute/foo.slang.00",
        "tests/compute/foo.slang.6",
        "tests/compute/foo.slang.06",
        "tests/compute/foo.slang.60",
        "tests/compute/foo.slang.2147483647",
        "tests/compute/foo.slang.2147483648",
        "tests/compute/foo.slang.9999999999999999",
        "tests/compute/foo.slang.x",
        "tests/compute/foo.slang.",
    ];
    let native = Command::new(env::var_os("RSLANG_IR_MODULE_PROBE").unwrap())
        .arg("test-tools")
        .arg(exe)
        .args(args)
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let mut out = Vec::new();
    let path = Some(exe.as_os_str().as_bytes());
    for result in [
        get_exe_directory_path(path),
        get_dll_directory_path(path),
        get_root_path(path),
    ] {
        out.extend_from_slice(b"0\t");
        out.extend_from_slice(&result.unwrap());
        out.push(b'\n');
    }
    out.extend_from_slice(b"0\n");
    set_session_default_prelude_from_exe_path(path, |lang, prelude| {
        write!(out, "{}\t", lang as i32).unwrap();
        out.extend_from_slice(prelude.to_bytes());
    })
    .unwrap();
    for result in [
        0,
        0x8000_4004u32 as i32,
        0x8200_0006u32 as i32,
        FAIL,
        NOT_AVAILABLE,
        rslang::platform::NOT_IMPLEMENTED,
        1,
    ] {
        out.push(b'0' + get_return_code(result) as u8);
    }
    for code in 0..=5 {
        out.push(b'0' + u8::from(get_return_code_from_int(code).is_done()));
    }
    writeln!(out, "\n{}", unsafe { get_available_apis() }).unwrap();
    for ty in [RenderApiType::Unknown]
        .into_iter()
        .chain(INFOS.iter().map(|x| x.ty))
        .chain([RenderApiType::CountOf])
    {
        let available = unsafe { RenderApiConfig::default().calc_has_api(ty) };
        write!(out, "{}\t{}\t", ty as i32, u8::from(available)).unwrap();
        out.extend_from_slice(ty.api_name());
        if let Some(info) = ty.info() {
            out.push(b'\t');
            out.extend_from_slice(info.names);
            out.push(b'\t');
            out.extend_from_slice(info.language_names);
        }
        out.push(b'\n');
    }
    let prefix = b"file.slang\0junk";
    writeln!(
        out,
        "{}{}{}{}",
        u8::from(entry_matches_subtest(
            prefix,
            b"file.slang",
            b"file.slang",
            0
        )),
        u8::from(entry_matches_subtest(
            b"file.slang.6",
            b"file.slang",
            b"file.slang.6\0junk",
            6
        )),
        u8::from(entry_matches_subtest(b"", b"", b"", 0)),
        get_subtest_index(b"file.slangabcde.6", prefix)
    )
    .unwrap();
    let file = b"tests/compute/foo.slang";
    for entry in args.map(str::as_bytes) {
        write!(
            out,
            "{}\t{}\t{}\t",
            find_api_type_by_name(entry) as i32,
            find_render_api_type(entry) as i32,
            find_implicit_language_render_api_type(entry) as i32
        )
        .unwrap();
        for result in [
            find_api_flags_by_name(entry),
            parse_api_flags(entry, 0x10000011),
        ] {
            write!(
                out,
                "{}\t{}\t",
                result.err().unwrap_or(0),
                result.unwrap_or(123)
            )
            .unwrap();
        }
        write!(
            out,
            "{}\t{}\t",
            u8::from(has_deferred_core_module(&[b"tool", entry])),
            get_subtest_index(entry, file)
        )
        .unwrap();
        for (i, stem) in [
            (0, file.as_slice()),
            (6, b"tests/compute/foo.slang.6"),
            (60, b"tests/compute/foo.slang.60"),
        ] {
            for flag in [
                entry_matches_subtest(entry, file, stem, i),
                is_subtest_excluded(&[entry], &[], file, stem, i),
                is_subtest_excluded(&[], &[entry], file, stem, i),
            ] {
                out.push(b'0' + u8::from(flag));
            }
        }
        out.push(b'\n');
    }
    assert_eq!(
        String::from_utf8(out).unwrap(),
        String::from_utf8(native.stdout).unwrap()
    );
}
