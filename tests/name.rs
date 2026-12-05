use std::{env, fmt::Write, process::Command};

use rslang::name::{NamePool, get_c_str, get_text, get_unowned_text};

fn hex_bytes(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}

#[test]
#[ignore = "requires the native Slang parity probe built by GitHub Actions"]
fn matches_upstream_slang() {
    let probe = env::var_os("SLANG_LEXER_FOUNDATIONS").expect("set SLANG_LEXER_FOUNDATIONS");
    let native = Command::new(probe)
        .arg("name")
        .output()
        .expect("run the Slang probe");
    assert!(
        native.status.success(),
        "Slang probe exited with {}: {}",
        native.status,
        String::from_utf8_lossy(&native.stderr)
    );
    let mut output = String::new();
    writeln!(
        output,
        "missing\t{}\t{}\t{}",
        get_text(None).len(),
        get_unowned_text(None).len(),
        get_c_str(None).is_none(),
    )
    .unwrap();

    let mut pool = NamePool::default();
    let mut separate = NamePool::default();
    for bytes in [&b""[..], b"probe", b"x", b"x\0y", b"x\0z", b"\0x", b"\x80"] {
        let missing = pool.lookup(bytes).is_none();
        let name = pool.intern(bytes);
        writeln!(
            output,
            "name\t{}\t{missing}\t{}\t{}\t{}\t{}\t{}\t{}",
            hex_bytes(bytes),
            pool.lookup(bytes).as_ref() == Some(&name),
            pool.intern(bytes.to_vec()) == name,
            separate.intern(bytes) == name,
            hex_bytes(&get_text(Some(&name))),
            hex_bytes(get_unowned_text(Some(&name))),
            hex_bytes(get_c_str(Some(&name)).unwrap().to_bytes()),
        )
        .unwrap();
    }
    assert_eq!(output, String::from_utf8(native.stdout).unwrap());
}
