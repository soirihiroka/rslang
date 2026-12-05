use std::{
    env,
    fmt::Write,
    process::Command,
    sync::{Arc, Barrier, Mutex},
};

use rslang::{
    include_system::{
        Blob, IncludeFileSystem, IncludeMode, IncludeSystem, NOT_FOUND, OK, PathType,
        SearchDirectory, SearchDirectoryList, SlangResult,
    },
    source_loc::{PathInfo, SourceManager},
};

const DENIED: SlangResult = 0x8007_0005_u32 as i32;
const NOT_IMPLEMENTED: SlangResult = 0x8000_4001_u32 as i32;

type File = (&'static [u8], Option<&'static [u8]>, &'static [u8]);
static FILES: &[File] = &[
    (b"app/shared.h", Some(b"local-id"), b"head"),
    (b"lib/shared.h", Some(b"lib-id"), b"head"),
    (b"lib/directory", Some(b"dir-file"), b"head"),
    (b"sdk/extra.h", Some(b"extra-id"), b"head"),
    (b"/absolute.h", Some(b"abs-id"), b"head"),
    (b"\\root.h", Some(b"backslash-id"), b"head"),
    (b"plain.h", Some(b"plain-id"), b"head"),
    (b"app/raw.h", Some(b"bom-id"), b"\xef\xbb\xbfdata"),
    (b"alt/raw.h", Some(b"bom-id"), b"\xef\xbb\xbfdata"),
    (b"app/late.h", Some(b"late-id"), b"\xef\xbb\xbflate"),
    (b"app/fail.h", Some(b"fail-id"), b"head"),
    (b"app/noid.h", Some(b""), b"head"),
    (b"app/identity-error.h", None, b"head"),
    (b"./unsimplified", Some(b"literal-id"), b"head"),
];

fn find_case(path: &[u8]) -> Option<&'static File> {
    FILES.iter().find(|(name, _, _)| *name == path)
}

fn fixture_blob(bytes: &[u8]) -> Option<Blob> {
    let mut terminated = bytes.to_vec();
    terminated.push(0);
    Some(terminated.into())
}

#[derive(Default)]
struct FixtureFileSystem {
    trace: Mutex<Vec<String>>,
    load_barrier: Option<Arc<Barrier>>,
}

impl FixtureFileSystem {
    fn record(&self, operation: &str, path: &[u8]) {
        self.trace.lock().unwrap().push(format!(
            "{operation}:{}",
            std::str::from_utf8(path).unwrap()
        ));
    }
}

impl IncludeFileSystem for FixtureFileSystem {
    fn combined_path(
        &self,
        from_type: PathType,
        from: &[u8],
        path: &[u8],
    ) -> Result<Option<Blob>, SlangResult> {
        let kind = if from_type == PathType::File {
            "f"
        } else {
            "d"
        };
        self.record(
            &format!("combine:{kind}:{}", std::str::from_utf8(from).unwrap()),
            path,
        );
        if path == b"empty-combination" {
            return Ok(None);
        }
        let prefix = if from_type == PathType::File {
            from.rsplitn(2, |&byte| byte == b'/').nth(1).unwrap_or(b"")
        } else {
            from
        };
        let mut combined = prefix.to_vec();
        if !combined.is_empty() {
            combined.push(b'/');
        }
        combined.extend_from_slice(path);
        Ok(fixture_blob(&combined))
    }

    fn simplified_path(&self, path: &[u8]) -> Result<Option<Blob>, SlangResult> {
        self.record("simplify", path);
        match path {
            b"./unsimplified" => Err(NOT_IMPLEMENTED),
            b"app/x/../shared.h" => Ok(fixture_blob(b"app/shared.h")),
            _ => Ok(fixture_blob(path)),
        }
    }

    fn path_type(&self, path: &[u8]) -> Result<PathType, SlangResult> {
        self.record("type", path);
        match path {
            b"app/denied.h" => Err(DENIED),
            b"app/directory" => Ok(PathType::Directory),
            _ => find_case(path).map(|_| PathType::File).ok_or(NOT_FOUND),
        }
    }

    fn unique_identity(&self, path: &[u8]) -> Result<Option<Blob>, SlangResult> {
        self.record("identity", path);
        find_case(path)
            .and_then(|(_, identity, _)| *identity)
            .map(fixture_blob)
            .ok_or(DENIED)
    }

    fn load_file(&self, path: &[u8], out_blob: &mut Option<Blob>) -> SlangResult {
        self.record("load", path);
        if path == b"app/fail.h" {
            *out_blob = Some(Arc::from(&b"partial"[..]));
            return DENIED;
        }
        let Some((_, _, data)) = find_case(path) else {
            return DENIED;
        };
        if let Some(barrier) = &self.load_barrier {
            barrier.wait();
        }
        *out_blob = Some(Arc::from(*data));
        7
    }
}

fn directory(path: &[u8]) -> SearchDirectory {
    SearchDirectory {
        path: path.to_vec(),
    }
}

fn normal(path: &[u8], identity: &[u8]) -> PathInfo {
    PathInfo::normal(path.to_vec(), identity.to_vec())
}

fn append_hex(output: &mut String, bytes: &[u8]) {
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
}

fn append_path(output: &mut String, path: &PathInfo) {
    write!(output, "\t{}\t", path.kind as u8).unwrap();
    append_hex(output, &path.found_path);
    output.push('\t');
    append_hex(output, &path.unique_identity);
}

fn append_blob(output: &mut String, blob: Option<&[u8]>) {
    if let Some(bytes) = blob {
        append_hex(output, bytes);
    } else {
        output.push('-');
    }
}

#[test]
#[ignore = "requires the pinned Slang native include probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_PROBE").expect("set SLANG_LEXER_PROBE");
    let upstream = Command::new(probe)
        .arg("include-system")
        .output()
        .expect("run the Slang include probe");
    assert!(
        upstream.status.success(),
        "{}",
        String::from_utf8_lossy(&upstream.stderr)
    );

    let fs = FixtureFileSystem::default();
    let directories = SearchDirectoryList {
        parent: Some(Arc::new(SearchDirectoryList {
            parent: None,
            directories: vec![directory(b"sdk")],
        })),
        directories: vec![directory(b"missing"), directory(b"lib")],
    };
    let manager = SourceManager::default();
    let late = manager.create_source_file_with_size(normal(b"app/late.h", b"late-id"), 7);
    manager.add_source_file(b"late-id".to_vec(), Arc::clone(&late));
    let fail = manager.create_source_file_with_size(normal(b"app/fail.h", b"fail-id"), 4);
    manager.add_source_file(b"fail-id".to_vec(), fail);
    let includes = IncludeSystem::new(Some(&directories), &fs, Some(&manager));
    let mut result = String::new();
    for (target, base, mode) in [
        (&b"shared.h"[..], &b"app/main.slang"[..], IncludeMode::Quote),
        (b"shared.h", b"app/main.slang", IncludeMode::System),
        (b"x/../shared.h", b"app/main.slang", IncludeMode::Quote),
        (b"extra.h", b"app/main.slang", IncludeMode::System),
        (b"/absolute.h", b"app/main.slang", IncludeMode::System),
        (b"\\root.h", b"app/main.slang", IncludeMode::Quote),
        (b"plain.h", b"", IncludeMode::Quote),
        (b"./unsimplified", b"", IncludeMode::Quote),
        (b"directory", b"app/main.slang", IncludeMode::Quote),
        (b"denied.h", b"app/main.slang", IncludeMode::Quote),
        (b"noid.h", b"app/main.slang", IncludeMode::Quote),
        (b"identity-error.h", b"app/main.slang", IncludeMode::Quote),
        (b"empty-combination", b"app/main.slang", IncludeMode::Quote),
        (b"unavailable.h", b"app/main.slang", IncludeMode::Quote),
    ] {
        let mut path = normal(b"previous", b"previous-id");
        write!(
            result,
            "find\t{}",
            includes.find_file(target, base, &mut path, mode)
        )
        .unwrap();
        append_path(&mut result, &path);
        result.push('\n');
    }

    let without_manager = IncludeSystem::new(Some(&directories), &fs, None);
    let mut load = |system: &IncludeSystem<'_>, path: &[u8], identity: &[u8]| {
        let mut blob = Some(Arc::from(&b"prior"[..]));
        let mut file = Some(Arc::clone(&late));
        let status = system.load_file(&normal(path, identity), &mut blob, &mut file);
        write!(result, "load\t{status}\t").unwrap();
        append_blob(&mut result, blob.as_deref());
        result.push('\t');
        if let Some(file) = file {
            append_hex(&mut result, &file.read().unwrap().path().found_path);
        } else {
            result.push('-');
        }
        result.push('\n');
    };
    load(&includes, b"app/raw.h", b"bom-id");
    load(&includes, b"app/late.h", b"late-id");
    load(&includes, b"app/late.h", b"late-id");
    load(&includes, b"app/fail.h", b"fail-id");
    load(&includes, b"app/absent.h", b"absent-id");

    let child = SourceManager::new(Some(manager.clone()), None);
    let child_includes = IncludeSystem::new(Some(&directories), &fs, Some(&child));
    load(&child_includes, b"alt/raw.h", b"bom-id");
    load(&without_manager, b"app/raw.h", b"bom-id");
    load(&without_manager, b"app/fail.h", b"fail-id");
    load(&without_manager, b"app/absent.h", b"absent-id");
    let mut path = PathInfo::default();
    let mut blob = None;
    let status = without_manager.find_and_load_file(
        b"shared.h",
        b"app/main.slang",
        &mut path,
        &mut blob,
        IncludeMode::Quote,
    );
    write!(result, "find and load\t{status}").unwrap();
    append_path(&mut result, &path);
    result.push('\t');
    append_blob(&mut result, blob.as_deref());
    writeln!(
        result,
        "\ncounts\t{}\t{}",
        manager.source_files().len(),
        child.source_files().len()
    )
    .unwrap();
    for call in fs.trace.lock().unwrap().iter() {
        writeln!(result, "{call}").unwrap();
    }

    assert_eq!(result, String::from_utf8(upstream.stdout).unwrap());
}

#[test]
fn concurrent_loads_publish_one_source_file() {
    let fs = FixtureFileSystem {
        load_barrier: Some(Arc::new(Barrier::new(2))),
        ..Default::default()
    };
    let manager = SourceManager::default();
    let path = normal(b"app/raw.h", b"bom-id");
    let (left, right) = std::thread::scope(|scope| {
        let load = || {
            let mut blob = None;
            let mut file = None;
            let include = IncludeSystem::new(None, &fs, Some(&manager));
            assert_eq!(include.load_file(&path, &mut blob, &mut file), OK);
            (file.unwrap(), blob.unwrap().len())
        };
        let left = scope.spawn(load);
        let right = scope.spawn(load);
        (left.join().unwrap(), right.join().unwrap())
    });
    assert!(Arc::ptr_eq(&left.0, &right.0));
    assert_eq!(manager.source_files().len(), 1);
    let mut lengths = [left.1, right.1];
    lengths.sort_unstable();
    assert_eq!(lengths, [4, 7]);
}
