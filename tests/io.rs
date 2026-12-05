#[cfg(target_os = "linux")]
mod linux {

    use std::{
        collections::HashSet,
        env,
        ffi::{CStr, CString},
        fmt::Write as _,
        fs,
        os::unix::{
            ffi::OsStrExt,
            fs::{PermissionsExt, symlink},
        },
        path::{Path, PathBuf},
        process::Command,
        slice,
    };

    use rslang::{
        blob::ScopedAllocation,
        include_system::OK,
        io::{self, LockFile, LockFileGuard, LockType, SimplifyStyle, Uri},
    };

    fn flag(value: bool) -> u8 {
        value.into()
    }

    fn hex(out: &mut String, bytes: &[u8]) {
        for byte in bytes {
            write!(out, "{byte:02x}").unwrap();
        }
    }

    fn field(out: &mut String, bytes: &[u8]) {
        hex(out, bytes);
        out.push(':');
    }

    fn paths(out: &mut String) {
        for input in [
            "",
            "/",
            "//",
            "///",
            "./",
            ".",
            "..",
            "a/../",
            "a..",
            "a.",
            "a:b",
            "C:",
            "C:/",
            "C://",
            "C:\\a\\sub\\..\\file.ext",
            "a:/what/.././../is/./../this/./",
            "/a/..",
            "/..",
            "./../",
            "/file",
            "parent.ext/child",
            ".hidden",
            "a//b/..//",
            "a\\b//c/",
        ] {
            let path = input.as_bytes();
            field(out, io::path_file_name(path));
            field(out, io::path_parent(path));
            field(out, io::path_file_name_without_extension(path));
            field(out, io::path_without_extension(path));
            field(out, &io::replace_extension(path, b"new"));
            let ext = io::path_extension(path);
            write!(out, "{}:", flag(ext.is_some())).unwrap();
            field(out, ext.unwrap_or_default());
            write!(
                out,
                "{}:{}:{}:",
                flag(io::has_path(path)),
                flag(io::is_absolute_path(path)),
                flag(io::has_relative_element(path)),
            )
            .unwrap();
            let parts = io::split_path(path);
            write!(out, "{}:", parts.len()).unwrap();
            for part in parts {
                hex(out, part);
                out.push(',');
            }
            out.push(':');
            field(out, &io::simplify_path(path));
            for style in [
                SimplifyStyle::Normal,
                SimplifyStyle::AbsoluteOnly,
                SimplifyStyle::NoRoot,
                SimplifyStyle::AbsoluteOnlyAndNoRoot,
            ] {
                let mut result = b"$".to_vec();
                write!(out, "{}:", io::simplify_path_into(path, style, &mut result)).unwrap();
                field(out, &result);
            }
            hex(out, &io::combine_three_paths(path, b"new", b"file"));
            out.push('\n');
        }
    }

    fn uris(out: &mut String) {
        for input in [
            "file://path%20name",
            "file://%20",
            "file://a%20?x=1",
            "file://path%",
            "file://path%2",
            "file://path%2g",
            "file://path%g0",
            "file://path%gg",
            "file://path%2?x=1",
            "http://hi%80%FF",
            "https:///C:%5Cdir/file",
            "http://a%00b",
            "x?y://data",
            "no-protocol",
            "file://",
        ] {
            let uri = Uri::new(input.as_bytes());
            write!(out, "{}:", flag(uri.is_local_file())).unwrap();
            field(out, uri.protocol());
            hex(out, &uri.path());
            out.push('\n');
        }
        for bytes in [b"prefix\0file://name".as_slice(), b"file://x\0tail"] {
            let uri = Uri::new(bytes);
            field(out, uri.protocol());
            hex(out, &uri.path());
            out.push('\n');
        }
        writeln!(out, "{}", flag(Uri::new(b"x\0a") == Uri::new(b"x\0b"))).unwrap();
        let uri = Uri::from_local_file_path(b"C:\\foo \t%/\x80\xff");
        field(out, uri.as_bytes());
        hex(out, &uri.path());
        out.push('\n');
    }

    fn directory_entries(out: &mut String, path: &[u8], pattern: Option<&CStr>) {
        let mut entries = Vec::new();
        let status = io::find_in_path(path, pattern, |kind, name| {
            entries.push((name.to_vec(), kind));
        });
        entries.sort_by(|first, second| first.0.cmp(&second.0));
        write!(out, "{status}:").unwrap();
        for (name, kind) in entries {
            write!(out, "{}:", kind as u32).unwrap();
            hex(out, &name);
            out.push(',');
        }
        out.push('\n');
    }

    fn files(out: &mut String, root: &[u8]) {
        let nested = io::combine_three_paths(root, b"dir", b"child");
        let plain = io::combine_three_paths(root, b"dir", b"plain.txt");
        let text_path = io::combine_three_paths(root, b"dir", b"text");
        let link = io::combine_path(root, b"link");
        let missing = io::combine_path(root, b"missing");
        let missing_link = io::combine_three_paths(root, b"dir", b"missing.txt");
        let fifo = io::combine_three_paths(root, b"dir", b"pipe.txt");
        let text_link = io::combine_three_paths(root, b"dir", b"linked.txt");
        let content = b"\xef\xbb\xbffirst\r\nsecond\rthird\n";
        writeln!(
            out,
            "{}:{}:{}:{}:{}",
            flag(io::create_directory_recursive(&nested)),
            flag(io::create_directory_recursive(&nested)),
            flag(io::create_directory(&nested)),
            io::write_all_bytes(&plain, content),
            flag(io::create_directory_recursive(&io::combine_path(
                &plain, b"child"
            ))),
        )
        .unwrap();
        write!(
            out,
            "{}:{}:{}:",
            flag(io::file_exists(&plain)),
            flag(io::file_exists(&missing)),
            io::make_executable(&plain),
        )
        .unwrap();
        let mode = fs::metadata(Path::new(std::ffi::OsStr::from_bytes(&plain)))
            .unwrap()
            .permissions()
            .mode();
        writeln!(out, "{}", flag(mode & 0o100 != 0)).unwrap();

        let mut read = b"$".to_vec();
        write!(out, "{}:", io::read_all_text(&missing, &mut read)).unwrap();
        field(out, &read);
        write!(out, "{}:", io::read_all_text(&plain, &mut read)).unwrap();
        hex(out, &read);
        out.push('\n');
        let mut bytes = Vec::new();
        write!(out, "{}:", io::read_all_bytes(&plain, &mut bytes)).unwrap();
        field(out, &bytes);
        let mut memory = ScopedAllocation::default();
        let status = io::read_all_bytes_terminated(&plain, &mut memory);
        assert!(!memory.data().is_null());
        write!(out, "{status}:").unwrap();
        let memory_bytes =
            unsafe { slice::from_raw_parts(memory.data(), memory.size_in_bytes() + 1) };
        let (&terminator, data) = memory_bytes.split_last().unwrap();
        field(out, data);
        write!(
            out,
            "{terminator}:{}:{}:",
            io::write_all_text_if_changed(&plain, &read),
            io::read_all_bytes(&plain, &mut bytes),
        )
        .unwrap();
        hex(out, &bytes);
        out.push('\n');
        write!(
            out,
            "{}:{}:",
            io::write_all_text(&text_path, b"A\rB\r\nC\nD\0E"),
            io::read_all_bytes(&text_path, &mut bytes),
        )
        .unwrap();
        field(out, &bytes);
        writeln!(
            out,
            "{}:{}:{}",
            io::write_native_text(&text_path, b""),
            io::read_all_bytes(&text_path, &mut bytes),
            bytes.len(),
        )
        .unwrap();

        symlink("dir", std::ffi::OsStr::from_bytes(&link)).unwrap();
        symlink("nowhere", std::ffi::OsStr::from_bytes(&missing_link)).unwrap();
        let fifo_path = CString::new(&fifo[..]).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo_path.as_ptr(), 0o600) }, 0);
        symlink("plain.txt", std::ffi::OsStr::from_bytes(&text_link)).unwrap();
        writeln!(out, "0:0:0:0").unwrap();
        for path in [
            &nested,
            &plain,
            &missing,
            &link,
            &missing_link,
            &fifo,
            &text_link,
        ] {
            let (status, kind) = match io::path_type(path) {
                Ok(kind) => (OK, kind as u32),
                Err(status) => (status, 99),
            };
            writeln!(out, "{status}:{kind}").unwrap();
        }
        let search = io::combine_path(root, b"dir");
        directory_entries(out, &search, Some(c"*.txt"));
        directory_entries(out, &search, None);
        let status = io::find_in_path(&missing, None, |_, _| panic!("missing entry"));
        writeln!(out, "{status}").unwrap();

        let backslash = io::combine_path(root, b"literal\\");
        let mut literal_child = backslash.clone();
        literal_child.extend_from_slice(b"/plain");
        write!(
            out,
            "{}:{}:",
            flag(io::create_directory(&backslash)),
            io::write_all_bytes(&literal_child, b""),
        )
        .unwrap();
        directory_entries(out, &backslash, None);
        writeln!(out, "{}", io::remove_nonempty(&backslash)).unwrap();

        let missing_status = io::canonical_path(&missing).unwrap_err();
        write!(out, "{missing_status}:").unwrap();
        // A failed native canonicalization leaves the caller's output untouched.
        field(out, b"$");
        let exe = env::current_exe().unwrap();
        let (status, canonical) = match io::canonical_path(&link) {
            Ok(path) => (OK, path),
            Err(status) => (status, Vec::new()),
        };
        writeln!(
            out,
            "{status}:{}:{}:{}:{}",
            flag(canonical == search),
            flag(io::paths_equal(&link, &search)),
            flag(!io::current_path().is_empty()),
            flag(io::executable_path() == exe.as_os_str().as_bytes()),
        )
        .unwrap();
        for (base, path) in [
            (&nested[..], &plain[..]),
            (&search, &io::combine_path(&link, b"child/../new.slang")),
            (
                &io::combine_path(&link, b"future/dir"),
                &io::combine_path(&search, b"future/src/file.slang"),
            ),
            (&search, &search),
            (&search, &io::combine_path(&search, b"missing/")),
            (&search, &io::combine_path(&search, b"missing/child/..")),
            (&search, &io::combine_path(&search, b"missing/.")),
            (b"nonexistent/dir", b"nonexistent/src/file"),
            (b"nonexistent/dir", b"./nonexistent/src/file"),
            (b"D:\\cache", b"C:\\src\\module.slang"),
        ] {
            hex(out, &io::relative_path(base, path));
            out.push('\n');
        }
        writeln!(
            out,
            "{}:{}:{}:{}:{}:{}",
            io::remove_path(&search),
            io::remove_nonempty(&search),
            flag(io::file_exists(&search)),
            io::remove_nonempty(&missing),
            io::remove_file(&link),
            io::remove_file(&link),
        )
        .unwrap();
    }

    fn temporary_and_locks(out: &mut String, root: &[u8]) {
        let mut files = HashSet::new();
        for _ in 0..3 {
            let path = io::generate_temporary(b"rslang-io").unwrap();
            let fresh = files.insert(path.clone());
            writeln!(
                out,
                "{OK}:{}:{}:{}:{}",
                flag(io::file_exists(&path)),
                flag(fresh),
                io::remove_file(&path),
                flag(io::file_exists(&path)),
            )
            .unwrap();
        }
        let path = io::combine_path(root, b"lock");
        let mut first = LockFile::default();
        let mut second = LockFile::default();
        use LockType::{Exclusive, Shared};
        write!(
            out,
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:",
            flag(first.is_open()),
            first.try_lock(Exclusive),
            first.open(&path),
            second.open(&path),
            first.lock(Exclusive),
            second.try_lock(Shared),
            second.try_lock(Exclusive),
            first.unlock(),
            second.try_lock(Shared),
            first.try_lock(Shared),
            first.unlock(),
            second.unlock(),
        )
        .unwrap();
        {
            let _guard = LockFileGuard::new(&first, Exclusive);
            write!(out, "{}:", second.try_lock(Exclusive)).unwrap();
        }
        write!(out, "{}:{}:", second.try_lock(Exclusive), second.unlock()).unwrap();
        first.close();
        second.close();
        writeln!(
            out,
            "{}:{}:{}",
            flag(first.is_open()),
            flag(second.is_open()),
            io::remove_file(&path),
        )
        .unwrap();
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let mut template = env::temp_dir().join("rslang-io-parity-XXXXXX");
            let mut bytes = CString::new(template.as_os_str().as_bytes())
                .unwrap()
                .into_bytes_with_nul();
            assert!(!unsafe { libc::mkdtemp(bytes.as_mut_ptr().cast()) }.is_null());
            template = PathBuf::from(std::ffi::OsStr::from_bytes(&bytes[..bytes.len() - 1]));
            Self(template)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    #[ignore = "requires the I/O probe built with the pinned Slang source"]
    fn file_path_uri_and_lock_io_match_cpp() {
        let scratch = Scratch::new();
        let output = Command::new(env::var_os("SLANG_LEXER_PROBE").unwrap())
            .arg("io")
            .arg(&scratch.0)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let cpp = String::from_utf8(output.stdout).unwrap();
        let mut rust = String::new();
        paths(&mut rust);
        uris(&mut rust);
        files(&mut rust, scratch.0.as_os_str().as_bytes());
        temporary_and_locks(&mut rust, scratch.0.as_os_str().as_bytes());
        assert_eq!(rust.lines().count(), cpp.lines().count());
        for (index, (actual, expected)) in rust.lines().zip(cpp.lines()).enumerate() {
            assert_eq!(actual, expected, "I/O case {}", index + 1);
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::{fs, path::PathBuf};

    use rslang::{include_system::OK, io};

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn recursive_remove_treats_embedded_null_as_one_path() {
        let base = io::generate_temporary(b"rslang-io").unwrap();
        let scratch = Scratch(PathBuf::from(std::str::from_utf8(&base).unwrap()));
        assert_eq!(io::remove_file(&base), OK);
        fs::create_dir(&scratch.0).unwrap();
        let first = io::combine_path(&base, b"first");
        let second = io::combine_path(&base, b"second");
        assert!(io::create_directory(&first));
        assert!(io::create_directory(&second));
        let mut input = first.clone();
        input.push(0);
        input.extend_from_slice(&second);
        assert_eq!(io::remove_nonempty(&input), OK);
        assert!(!io::file_exists(&first));
        assert!(io::file_exists(&second));
    }
}
