use std::{env, path::PathBuf};

fn main() {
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
