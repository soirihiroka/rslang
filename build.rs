use std::{env, io::Write, path::PathBuf, process::Stdio};

fn main() {
    configure_backtrace();
    build_compression_libraries();
    println!("cargo:rerun-if-changed=external/cmark");
    let build_directory = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("cmark");
    let library_directory = build_directory.join("lib");
    cmake::Config::new("external/cmark")
        .out_dir(&build_directory)
        .profile("Release")
        .define("BUILD_SHARED_LIBS", "OFF")
        .define("BUILD_TESTING", "OFF")
        .define("CMAKE_ARCHIVE_OUTPUT_DIRECTORY", &library_directory)
        .define("CMAKE_ARCHIVE_OUTPUT_DIRECTORY_RELEASE", &library_directory)
        .build_target("libcmark-gfm")
        .build();

    println!(
        "cargo:rustc-link-search=native={}",
        library_directory.display()
    );
    println!("cargo:rustc-link-lib=static=cmark-gfm");
}

fn build_compression_libraries() {
    println!("cargo:rerun-if-changed=external/lz4/lib");
    cc::Build::new()
        .file("external/lz4/lib/lz4.c")
        .compile("rslang-lz4");

    println!("cargo:rerun-if-changed=external/miniz");
    let build_directory = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("miniz");
    let library_directory = build_directory.join("lib");
    cmake::Config::new("external/miniz")
        .out_dir(&build_directory)
        .profile("Release")
        .define("BUILD_SHARED_LIBS", "OFF")
        .define("BUILD_EXAMPLES", "OFF")
        .define("BUILD_TESTS", "OFF")
        .define("INSTALL_PROJECT", "OFF")
        .define("CMAKE_POSITION_INDEPENDENT_CODE", "ON")
        .define("CMAKE_ARCHIVE_OUTPUT_DIRECTORY", &library_directory)
        .define("CMAKE_ARCHIVE_OUTPUT_DIRECTORY_RELEASE", &library_directory)
        .build_target("miniz")
        .build();

    println!(
        "cargo:rustc-link-search=native={}",
        library_directory.display()
    );
    println!("cargo:rustc-link-lib=static=miniz");
}

fn configure_backtrace() {
    println!("cargo:rustc-check-cfg=cfg(slang_android_has_backtrace)");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }

    // Use the same header and target API condition as the pinned C++ build.
    let mut child = cc::Build::new()
        .get_compiler()
        .to_command()
        .args(["-E", "-P", "-x", "c", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the Android NDK preprocessor");
    child
        .stdin
        .take()
        .expect("open Android NDK preprocessor input")
        .write_all(b"#include <features.h>\n#if __ANDROID_API__ >= 33\nRSLANG_ANDROID_HAS_BACKTRACE\n#endif\n")
        .expect("send Android NDK preprocessor input");
    let output = child
        .wait_with_output()
        .expect("query Android NDK target API");
    assert!(
        output.status.success(),
        "query Android NDK target API: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    if String::from_utf8_lossy(&output.stdout)
        .lines()
        .any(|line| line.trim() == "RSLANG_ANDROID_HAS_BACKTRACE")
    {
        println!("cargo:rustc-cfg=slang_android_has_backtrace");
    }
}
