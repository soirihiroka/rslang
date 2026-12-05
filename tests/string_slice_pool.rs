use std::{env, fmt::Write, process::Command};

use rslang::string_slice_pool::{Handle, StringSlicePool, Style};

fn hex_bytes(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}

#[test]
fn clone_default_handles() {
    // Upstream's copy requests a zero-size arena allocation when the pool
    // only contains its built-in handles.
    let pool = StringSlicePool::new(Style::Default).clone();
    assert_eq!(pool.len(), 2);
    assert_eq!(pool.get(Handle::NULL), None);
    assert_eq!(pool.find(&[]), Some(Handle::EMPTY));
}

#[test]
#[ignore = "requires the native Slang parity probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_FOUNDATIONS").expect("set SLANG_LEXER_FOUNDATIONS");
    let native = Command::new(probe)
        .arg("string-slice-pool")
        .output()
        .expect("run the Slang probe");
    assert!(
        native.status.success(),
        "Slang probe exited with {}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    let index = |handle: Option<Handle>| handle.map_or(-1, |handle| handle.index() as i64);
    for style in [Style::Default, Style::Empty] {
        let mut pool = StringSlicePool::new(style);
        writeln!(
            output,
            "initial\t{}\t{}\t{}",
            pool.len(),
            pool.first_added_index(),
            index(pool.find(&[])),
        )
        .unwrap();
        if style == Style::Default {
            writeln!(
                output,
                "default handles\t{}\t{}\t{}",
                pool.add_c_str(None).index(),
                pool.get(Handle::NULL).is_none(),
                pool.is_default_handle(Handle::EMPTY)
            )
            .unwrap();
        }
        writeln!(
            output,
            "null representation\t{}",
            pool.add_representation(None).index()
        )
        .unwrap();
        writeln!(
            output,
            "empty c string\t{}",
            pool.add_c_str(Some(c"")).index()
        )
        .unwrap();
        let held = pool.add_and_get(b"held");
        for bytes in [&b"blue"[..], b"", b"a\0b", b"blue", b"\x80", b"a\0c"] {
            let (handle, found) = pool.find_or_add(bytes);
            writeln!(
                output,
                "slice\t{}\t{}\t{found}\t{}\t{}\t{}",
                hex_bytes(bytes),
                handle.index(),
                index(pool.find(bytes)),
                hex_bytes(pool.get_terminated(handle).unwrap()),
                pool.get(Handle::from_raw(handle.index() as u32)) == Some(bytes),
            )
            .unwrap();
        }
        writeln!(output, "held\t{}", hex_bytes(held.bytes())).unwrap();
        let mut copy = pool.clone();
        let other_style = if style == Style::Default {
            Style::Empty
        } else {
            Style::Default
        };
        let mut assigned = StringSlicePool::new(other_style);
        assigned.clone_from(&pool);
        writeln!(
            output,
            "copy\t{}\t{}\t{}\t{}",
            copy == pool,
            assigned == pool,
            index(copy.find(b"blue")),
            assigned.has(b"held")
        )
        .unwrap();
        for slice in copy.added() {
            writeln!(output, "added\t{}", hex_bytes(slice)).unwrap();
        }
        pool.clear();
        writeln!(output, "cleared\t{}\t{}", pool == copy, pool.len()).unwrap();
        pool.swap_with(&mut copy);
        writeln!(output, "swapped\t{}\t{}", pool == assigned, copy.len()).unwrap();
        let mut opposite = StringSlicePool::new(other_style);
        opposite.add(b"other");
        pool.swap_with(&mut opposite);
        writeln!(
            output,
            "cross-style swap\t{}\t{}\t{}\t{}",
            pool.style() as u8,
            opposite.style() as u8,
            index(pool.find(b"other")),
            index(opposite.find(b"blue"))
        )
        .unwrap();
    }
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}
