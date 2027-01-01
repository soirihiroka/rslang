// Emitter comparisons with Slang 3024065830519bee5e45a13599ee5a6051edd90b.
use rslang::{
    emit_metal_prelude as metal,
    emit_precedence::{EmitOp, EmitOpInfo, get_emit_op_for_op},
    extension_tracker::ShaderExtensionTracker,
    ir_insts_info::IrOp,
    profile::ProfileVersion,
    semantic_version::SemanticVersion,
    slang_string::StringBuilder,
    type_system_shared::BaseType,
};
use std::{io::Write, process::Command};

#[test]
fn associations_and_requirements() {
    let add = *EmitOp::Add.info();
    let assign = *EmitOp::Assign.info();
    assert!(add.left_precedence < add.right_precedence);
    assert!(assign.left_precedence > assign.right_precedence);
    assert_eq!(get_emit_op_for_op(IrOp::ConstexprShl), EmitOp::Lsh);
    assert_eq!(get_emit_op_for_op(IrOp::FRem), EmitOp::Rem);
    assert_eq!(get_emit_op_for_op(IrOp::INVALID), EmitOp::None);
    let mut t = ShaderExtensionTracker::default();
    t.require_base_type_extension(BaseType::UIntPtr);
    t.require_base_type_extension(BaseType::Int64);
    t.require_extension(b"custom");
    t.require_extension(b"custom");
    assert_eq!(
        t.extensions().collect::<Vec<_>>(),
        [
            b"GL_EXT_shader_explicit_arithmetic_types_int64".as_slice(),
            b"custom"
        ]
    );
}

fn dump(out: &mut Vec<u8>, bytes: &[u8]) {
    write!(out, "{}:", bytes.len()).unwrap();
    out.extend_from_slice(bytes);
}
fn tracker(out: &mut Vec<u8>, tracker: &ShaderExtensionTracker) {
    writeln!(
        out,
        "{} {}",
        tracker.required_profile_version().raw(),
        tracker.spirv_version().raw_value()
    )
    .unwrap();
    for extension in tracker.terminated_extensions() {
        dump(out, &extension[..extension.len() - 1]);
        write!(out, "{} ", extension.last().unwrap()).unwrap();
    }
    let mut builder = StringBuilder::default();
    builder.append(b"prefix\n");
    tracker.append_extension_require_lines_for_glsl(&mut builder);
    tracker.append_extension_require_lines_for_wgsl(&mut builder);
    dump(out, builder.bytes());
    out.push(b'\n');
}
fn info(out: &mut Vec<u8>, i: EmitOpInfo) {
    writeln!(
        out,
        "{} {} {}",
        i.op.unwrap_or("<context>"),
        i.left_precedence.0,
        i.right_precedence.0
    )
    .unwrap();
}
#[test]
#[ignore = "requires the pinned native emitter probe"]
fn operator_matrix_extensions_and_metal_prelude_match_slang() {
    let mut out = Vec::new();
    for op in EmitOp::ALL {
        let outer = *op.info();
        info(&mut out, outer);
        for child in EmitOp::ALL {
            let inner = *child.info();
            info(&mut out, outer.left_side(inner));
            info(&mut out, outer.right_side(inner));
        }
    }
    for i in 0..=IrOp::COUNT as i32 {
        writeln!(
            out,
            "{} {}",
            get_emit_op_for_op(IrOp::from_raw(i)) as i32,
            get_emit_op_for_op(IrOp::from_raw(i | (3 << IrOp::OTHER_SHIFT))) as i32
        )
        .unwrap();
    }
    use BaseType as T;
    let types = [
        T::Void,
        T::Bool,
        T::Int8,
        T::Int16,
        T::Int,
        T::Int64,
        T::UInt8,
        T::UInt16,
        T::UInt,
        T::UInt64,
        T::Half,
        T::Float,
        T::Double,
        T::Char,
        T::IntPtr,
        T::UIntPtr,
    ];
    assert_eq!(types.len(), T::CountOfPrimitives as usize);
    for ty in types {
        let mut t = ShaderExtensionTracker::default();
        t.require_base_type_extension(ty);
        t.require_base_type_extension(ty);
        tracker(&mut out, &t);
    }
    let mut t = ShaderExtensionTracker::default();
    t.require_extension(b"GL_external");
    t.require_base_type_extension(T::IntPtr);
    t.require_base_type_extension(T::Half);
    t.require_base_type_extension(T::UInt8);
    t.require_extension(b"GL_external");
    t.require_base_type_extension(T::UInt64);
    t.require_extension(b"");
    t.require_extension(b"GL_X\0suffix");
    t.require_version(ProfileVersion::GLSL_450);
    t.require_version(ProfileVersion::GLSL_330);
    t.require_spirv_version(SemanticVersion::new(1, 6, 1));
    t.require_spirv_version(SemanticVersion::new(1, 6, 0));
    tracker(&mut out, &t);
    for literal in [
        metal::MATRIX_COMP_MULT,
        metal::MATRIX_RESHAPE,
        metal::VECTOR_RESHAPE,
        metal::MATRIX_FMOD,
        metal::SIMDGROUP_MATRIX_OPS,
        metal::LOGGING,
        metal::TEXTURE_FENCE,
    ] {
        dump(&mut out, literal.as_bytes());
    }
    let native = Command::new(std::env::var_os("RSLANG_CAPABILITY_PROBE").unwrap())
        .arg("emission")
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    for (i, (a, b)) in out
        .split(|&b| b == b'\n')
        .zip(native.stdout.split(|&b| b == b'\n'))
        .enumerate()
    {
        assert_eq!(a, b, "row {i}");
    }
    assert_eq!(out.len(), native.stdout.len());
}
