// Compares the IR opcode info and stable-name translation units from pinned Slang.

use rslang::{
    ir_insts_info::{IrOp, IrOpFlags, find_ir_op, get_ir_op_info},
    ir_insts_stable_names::{INVALID_STABLE_NAME, get_opcode_stable_name, get_stable_name_opcode},
};

#[test]
fn opcodes_keep_flags_ranges_mnemonic_precedence_and_stable_identity() {
    assert_eq!(find_ir_op(b"nop"), IrOp::Nop);
    assert_eq!(find_ir_op(b"nop\0"), IrOp::INVALID);
    assert_eq!(find_ir_op(b"invalid"), IrOp::INVALID);
    assert_eq!(find_ir_op(b"DebugFunction"), IrOp::DebugFuncDecoration);

    let aux_bits = 7 << IrOp::OTHER_SHIFT;
    let encoded = IrOp::from_raw(IrOp::IntType.raw() | aux_bits);
    assert_eq!(get_ir_op_info(encoded), get_ir_op_info(IrOp::IntType));
    assert!(get_ir_op_info(encoded).flags.contains(IrOpFlags::HOISTABLE));
    assert!(encoded.is_in(IrOp::FirstBasicType, IrOp::LastBasicType));
    assert!(encoded.is_in(IrOp::FirstType, IrOp::LastType));
    assert!(!encoded.is_in(IrOp::FirstDecoration, IrOp::LastDecoration));
    assert_eq!(get_opcode_stable_name(encoded), INVALID_STABLE_NAME);
    assert_eq!(
        get_opcode_stable_name(IrOp::from_raw(-1)),
        INVALID_STABLE_NAME
    );
    assert_eq!(get_stable_name_opcode(INVALID_STABLE_NAME), IrOp::INVALID);
    assert_eq!(get_stable_name_opcode(usize::MAX), IrOp::INVALID);

    for invalid in [IrOp::INVALID, IrOp::from_raw(IrOp::OP_MASK)] {
        let info = get_ir_op_info(invalid);
        assert_eq!(info.name, b"invalid");
        assert_eq!(info.fixed_arg_count, 0);
        assert_eq!(info.flags, IrOpFlags::NONE);
    }

    for index in 0..IrOp::COUNT {
        let opcode = IrOp::from_raw(index as i32);
        let stable = get_opcode_stable_name(opcode);
        assert_ne!(stable, INVALID_STABLE_NAME, "opcode {index}");
        assert_eq!(
            get_stable_name_opcode(stable),
            opcode,
            "stable name {stable}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires pinned C++ IR opcode metadata and stable-name probe"]
fn ir_table_matches_pinned_slang_at_every_opcode_and_stable_name() {
    use std::{env, fmt::Write as _, process::Command};

    let probe = env::var_os("RSLANG_IR_INSTS_PROBE").unwrap();
    let output = Command::new(probe).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let mut actual = format!(
        "limits\t{}\t{}\t{}\t{}\t{}\n",
        IrOp::COUNT,
        IrOp::INVALID.raw(),
        IrOp::OP_MASK,
        IrOp::OTHER_SHIFT,
        INVALID_STABLE_NAME,
    );
    let mut max_stable_name = 0;
    for index in 0..IrOp::COUNT as i32 {
        let opcode = IrOp::from_raw(index);
        let info = get_ir_op_info(opcode);
        let encoded = IrOp::from_raw(index | (7 << IrOp::OTHER_SHIFT));
        let encoded_info = get_ir_op_info(encoded);
        let stable_name = get_opcode_stable_name(opcode);
        max_stable_name = max_stable_name.max(stable_name);
        writeln!(
            actual,
            "op\t{index}\t{}\t{}\t{}\t{}\t{}\t{stable_name}\t{}\t{}\t{}\t{}\t{}",
            std::str::from_utf8(info.name).unwrap(),
            info.fixed_arg_count,
            info.flags.0,
            u8::from(info.is_hoistable()),
            u8::from(info.is_global()),
            find_ir_op(info.name).raw(),
            get_opcode_stable_name(encoded),
            std::str::from_utf8(encoded_info.name).unwrap(),
            encoded_info.fixed_arg_count,
            encoded_info.flags.0,
        )
        .unwrap();
    }
    for stable in 0..=max_stable_name + 2 {
        writeln!(
            actual,
            "stable\t{stable}\t{}",
            get_stable_name_opcode(stable).raw()
        )
        .unwrap();
    }
    writeln!(
        actual,
        "invalid\t{}\t{}\t{}\t{}\t{}",
        find_ir_op(b"invalid").raw(),
        find_ir_op(b"not_an_ir_opcode").raw(),
        get_opcode_stable_name(IrOp::INVALID),
        get_stable_name_opcode(INVALID_STABLE_NAME).raw(),
        get_stable_name_opcode(usize::MAX).raw(),
    )
    .unwrap();
    writeln!(
        actual,
        "ranges\t{}\t{}\t{}\t{}\t{}\t{}",
        IrOp::FirstType.raw(),
        IrOp::LastType.raw(),
        IrOp::FirstBasicType.raw(),
        IrOp::LastBasicType.raw(),
        IrOp::FirstDecoration.raw(),
        IrOp::LastDecoration.raw(),
    )
    .unwrap();

    let expected = std::str::from_utf8(&output.stdout).unwrap();
    assert_eq!(actual.lines().count(), expected.lines().count());
    if let Some((actual, expected)) = actual.lines().zip(expected.lines()).find(|(a, b)| a != b) {
        panic!("first IR metadata mismatch\nRust: {actual}\nSlang: {expected}");
    }
}
