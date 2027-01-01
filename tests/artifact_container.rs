// Artifact container parity with Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    archive_file_system::ArchiveFileSystem,
    artifact_container_util::{
        filter, read_container, read_from_file_system, write_container, write_to_file_system,
    },
    artifact_desc_util::{ArtifactDesc, ArtifactKind as K, ArtifactPayload as P, ArtifactStyle},
    artifact_impl::{Artifact, ArtifactKeep},
    artifact_util::{associated, children, name},
    blob::{RawBlob, SlangBlob},
    castable::ComPtr,
    file_system::SlangFileSystemExt,
    include_system::OK,
    zip_file_system::ZipFileSystem,
};
use std::{ffi::CStr, fmt::Write as _, process::Command};

fn make(kind: K, payload: P, name: &[u8], text: Option<&[u8]>) -> Artifact {
    let a = Artifact::named(ArtifactDesc::new(kind, payload), name);
    if let Some(bytes) = text {
        a.add_blob(RawBlob::create(bytes));
    }
    a
}
fn add(parent: &Artifact, item: &Artifact, assoc: bool) {
    let raw = parent.get();
    let vtable = unsafe { &*(*raw).vtable };
    let append = if assoc {
        vtable.add_associated
    } else {
        vtable.add_child
    };
    unsafe { append(raw.cast(), item.get()) };
}
fn hierarchy() -> Artifact {
    let root = make(K::Container, P::Unknown, b"bundle", None);
    let shader = make(K::ObjectCode, P::SPIRV, b"dir/module.spv", Some(b"binary"));
    add(
        &shader,
        &make(K::Json, P::SourceMap, b"x-obfuscated.map", Some(b"{}")),
        true,
    );
    add(&root, &shader, false);
    add(&root, &make(K::Source, P::HLSL, b"", Some(b"code")), false);
    add(
        &root,
        &make(K::Source, P::Slang, b"", Some(b"source")),
        true,
    );
    root
}

#[test]
fn directories_zip_and_root_blob_preserve_their_distinct_layouts() {
    let base = std::env::temp_dir().join(format!("rslang-containers-{}", std::process::id()));
    std::fs::create_dir(&base).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(base.clone());
    let root = hierarchy();
    let write = |artifact: &Artifact, file: &str| {
        write_container(artifact, base.join(file).to_str().unwrap().as_bytes()).unwrap()
    };
    write(&root, "tree.dir");
    for (path, expected) in [
        ("tree/children/module/module.spv", b"binary".as_slice()),
        (
            "tree/children/module/associated/x-obfuscated/x-obfuscated.map",
            b"{}",
        ),
        ("tree/children/0/0.hlsl", b"code"),
        ("tree/associated/0/0.slang", b"source"),
    ] {
        assert_eq!(std::fs::read(base.join(path)).unwrap(), expected);
    }
    write(&root, "tree.zip");
    let archive = std::fs::read(base.join("tree.zip")).unwrap();
    let packed = make(K::Zip, P::Unknown, b"", Some(&archive));
    let opened = read_container(&packed).unwrap().unwrap();
    let shader = children(&opened)
        .into_iter()
        .find(|a| a.desc().payload == P::SPIRV)
        .unwrap();
    assert_eq!(
        associated(&shader)[0].desc().style,
        ArtifactStyle::Obfuscated
    );
    write(&shader, "output.spv");
    assert_eq!(std::fs::read(base.join("output.spv")).unwrap(), b"binary");
    assert!(read_container(&shader).is_err());
    assert!(
        filter(&make(K::Container, P::Unknown, b"", None))
            .unwrap()
            .is_none()
    );
    assert!(filter(&make(K::Source, P::HLSL, b"", None)).is_err());
}

fn status<T>(value: &Result<T, i32>) -> i32 {
    value.as_ref().err().copied().unwrap_or(OK)
}
fn hex(out: &mut String, data: &[u8]) {
    for b in data {
        write!(out, "{b:02x}").unwrap();
    }
}
fn trace(out: &mut String, artifact: Option<&Artifact>) {
    let Some(artifact) = artifact else {
        out.push_str("-\n");
        return;
    };
    let desc = artifact.desc();
    write!(out, "{} ", desc.packed()).unwrap();
    hex(out, &name(artifact).unwrap_or_default());
    out.push(' ');
    if desc.kind != K::Container {
        let read = artifact.load_blob(ArtifactKeep::No);
        write!(out, "{} ", status(&read)).unwrap();
        if let Ok(blob) = read {
            hex(out, blob.buffer().unwrap());
        }
    }
    let children = children(artifact);
    let associated = associated(artifact);
    writeln!(out, " {} {}", children.len(), associated.len()).unwrap();
    for item in children.iter().chain(&associated) {
        trace(out, Some(item));
    }
}
fn log_result(out: &mut String, result: Result<Option<Artifact>, i32>) {
    writeln!(out, "{}", status(&result)).unwrap();
    trace(out, result.unwrap_or_default().as_ref());
}

#[test]
#[ignore = "requires pinned native artifact-container probe"]
fn hierarchy_filter_and_ambiguous_directories_match_slang() {
    let mut out = String::new();
    let root = hierarchy();
    log_result(&mut out, filter(&root));
    for (kind, payload) in [
        (K::Container, P::Unknown),
        (K::Source, P::HLSL),
        (K::HumanText, P::Diagnostics),
    ] {
        log_result(&mut out, filter(&make(kind, payload, b"", None)));
    }
    let fs = ZipFileSystem::create().unwrap();
    writeln!(
        out,
        "{}",
        status(&write_to_file_system(&root, b"bundle.zip", &fs))
    )
    .unwrap();
    let archive = fs.query::<ArchiveFileSystem>().unwrap();
    let raw = archive.get();
    let mut blob = ComPtr::<SlangBlob>::default();
    let stored = unsafe { ((*(*raw).vtable).store_archive)(raw.cast(), true, blob.write_ref()) };
    writeln!(out, "{stored}").unwrap();
    let packed = make(K::Zip, P::Unknown, b"", None);
    packed.add_blob(blob);
    let read = read_container(&packed);
    writeln!(out, "{}", status(&read)).unwrap();
    let read = read.unwrap().unwrap();
    trace(&mut out, Some(&read));
    log_result(&mut out, filter(&read));
    for index in 0..5 {
        let fs = ZipFileSystem::create().unwrap();
        let raw = fs.get();
        let vtable = unsafe { &*(*raw).vtable };
        let save = |path: &CStr| {
            assert_eq!(
                unsafe { (vtable.save_file)(raw.cast(), path.as_ptr(), b"xyz".as_ptr().cast(), 3) },
                OK
            )
        };
        match index {
            0 => {
                save(c"file.slang");
                save(c"second.hlsl");
            }
            1 => save(c"runner"),
            2 => save(c"ignored.unknown-extension"),
            3 => {
                assert_eq!(
                    unsafe { (vtable.create_directory)(raw.cast(), c"children".as_ptr()) },
                    OK
                );
                save(c"children/stray.spv");
            }
            4 => writeln!(
                out,
                "{}",
                status(&write_to_file_system(
                    &make(K::Source, P::HLSL, b"", Some(b"foo")),
                    b"dir/name.zip",
                    &fs
                ))
            )
            .unwrap(),
            _ => unreachable!(),
        }
        log_result(
            &mut out,
            read_from_file_system(&fs.query::<SlangFileSystemExt>().unwrap()),
        );
    }
    let native = Command::new(std::env::var_os("SLANG_LEXER_PROBE").unwrap())
        .arg("artifact-container")
        .output()
        .unwrap();
    assert!(native.status.success(), "{native:?}");
    assert_eq!(out, String::from_utf8(native.stdout).unwrap());
}
