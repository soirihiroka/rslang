// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-dll-import.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::{CapabilityName, CapabilitySet},
    diagnostic_sink::DiagnosticSink,
    ir::{InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_insts_info::IrOp,
    ir_layout::{LayoutError, LayoutTarget, get_natural_size_and_alignment},
    ir_marshal_native_call::{
        data_type, get_native_func_type, is_function_signature_valid_for_native_call,
        marshal_native_call, parameter_types,
    },
};

#[derive(Default)]
struct DllImportContext {
    load_dll: Option<InstId>,
    load_func_ptr: Option<InstId>,
    get_buffer: Option<InstId>,
}

fn void_ptr(b: &mut IrBuilder<'_>) -> Result<InstId, IrError> {
    let void = b.get_type(IrOp::VoidType, &[])?;
    b.get_type(IrOp::PtrType, &[Some(void)])
}

fn intrinsic(
    b: &mut IrBuilder<'_>,
    slot: &mut Option<InstId>,
    params: &[InstId],
    ret: InstId,
    text: &[u8],
) -> Result<InstId, IrError> {
    if let Some(func) = *slot {
        return Ok(func);
    }
    let root = b.module().root();
    let func = b.with_fresh_context(|b| -> Result<InstId, IrError> {
        b.set_insert_location(InsertLocation::AtEnd(root));
        let func = b.create_func()?;
        b.set_insert_location(InsertLocation::AtEnd(func));
        let signature = b.get_func_type(ret, params, None)?;
        b.set_data_type(func, signature)?;
        let caps = CapabilitySet::from_capability(CapabilityName::lookup(b"cpp"));
        b.add_target_intrinsic_decoration(func, &caps, text, None)?;
        Ok(func)
    })?;
    *slot = Some(func);
    Ok(func)
}

fn std_call_argument_size(
    m: &mut IrModule,
    func: InstId,
    target: LayoutTarget,
) -> Result<u32, IrError> {
    let mut size = 0u32;
    for param in parameter_types(m, data_type(m, func)?)? {
        let ty = m.without_rate(Some(param))?.ok_or(IrError::InvalidPayload)?;
        // The original query leaves a zero-initialized size on layout failure.
        let layout = match get_natural_size_and_alignment(m, Some(target), ty) {
            Ok(layout) => layout,
            Err(LayoutError::Ir(error)) => return Err(error),
            Err(
                LayoutError::Unavailable | LayoutError::RecursiveType | LayoutError::Indeterminate,
            ) => continue,
        };
        size = size.wrapping_add((layout.size as u32).wrapping_add(3) & !3);
    }
    Ok(size)
}

impl DllImportContext {
    fn load_dll_func(&mut self, b: &mut IrBuilder<'_>) -> Result<InstId, IrError> {
        let string = b.get_type(IrOp::StringType, &[])?;
        let ptr = void_ptr(b)?;
        intrinsic(
            b,
            &mut self.load_dll,
            &[string],
            ptr,
            b"_slang_rt_load_dll($0)",
        )
    }

    fn load_func_ptr_func(&mut self, b: &mut IrBuilder<'_>) -> Result<InstId, IrError> {
        let string = b.get_type(IrOp::StringType, &[])?;
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let ptr = void_ptr(b)?;
        intrinsic(
            b,
            &mut self.load_func_ptr,
            &[ptr, string, uint],
            ptr,
            b"_slang_rt_load_dll_func($0, $1, $2)",
        )
    }

    // Slang declares this intrinsic factory alongside the two loader factories.
    #[allow(dead_code)]
    fn string_get_buffer_func(&mut self, b: &mut IrBuilder<'_>) -> Result<InstId, IrError> {
        let string = b.get_type(IrOp::StringType, &[])?;
        let character = b.get_type(IrOp::CharType, &[])?;
        let ptr = b.get_type(IrOp::PtrType, &[Some(character)])?;
        intrinsic(
            b,
            &mut self.get_buffer,
            &[string],
            ptr,
            b"const_cast<char*>($0.getBuffer())",
        )
    }

    fn process(
        &mut self,
        b: &mut IrBuilder<'_>,
        func: InstId,
        decoration: InstId,
        size: u32,
    ) -> Result<(), IrError> {
        let declared = data_type(b.module(), func)?;
        let native = get_native_func_type(b, declared)?;
        b.set_insert_location(InsertLocation::AtEnd(b.module().root()));
        let address = b.create_global_var(native, None)?;
        b.set_insert_location(InsertLocation::AtEnd(address));
        b.emit_block()?;
        let ptr = void_ptr(b)?;
        let null = b.get_null_pointer_value(Some(ptr))?;
        b.emit_return_value(Some(null))?;

        b.set_insert_location(InsertLocation::AtEnd(func));
        let entry = b.emit_block()?;
        let mut args = Vec::new();
        for ty in parameter_types(b.module(), declared)? {
            args.push(Some(b.emit_param(Some(ty))?));
        }
        let current = b.emit_load_as(Some(native), address)?;
        let boolean = b.get_type(IrOp::BoolType, &[])?;
        let uninitialized = b.emit_inst(IrOp::Eql, Some(boolean), &[Some(current), Some(null)])?;
        let init = b.emit_block()?;
        let after = b.emit_block()?;
        b.set_insert_location(InsertLocation::AtEnd(entry));
        b.emit_if(uninitialized, init, after)?;
        b.set_insert_location(InsertLocation::AtEnd(init));
        let import = b.module().require(decoration)?;
        let library = b
            .module()
            .matched_string_value(import.required_operand(0)?)?
            .to_owned();
        let symbol = b
            .module()
            .matched_string_value(import.required_operand(1)?)?
            .to_owned();
        let module_ptr = if library.is_empty() {
            null
        } else {
            let load = self.load_dll_func(b)?;
            let name = b.get_string_value(&library)?;
            b.emit_call(Some(ptr), load, &[Some(name)])?
        };
        let uint = b.get_type(IrOp::UIntType, &[])?;
        let size = b.get_int_value(uint, i64::from(size))?;
        let name = b.get_string_value(&symbol)?;
        let load_ptr = self.load_func_ptr_func(b)?;
        let loaded = b.emit_call(Some(ptr), load_ptr, &[module_ptr, name, size].map(Some))?;
        let cast = b.emit_bit_cast(native, loaded)?;
        b.emit_store(address, cast)?;
        b.emit_branch(after, &[])?;
        b.set_insert_location(InsertLocation::AtEnd(after));
        let callee = b.emit_load(address)?;
        let ret = marshal_native_call(b, declared, native, callee, &args)?;
        b.emit_return_value(Some(ret))?;
        Ok(())
    }
}

/// Each declaration owns a cached native function pointer. The loader
/// intrinsic declarations are shared by all imports in the module.
pub fn generate_dll_import_funcs(
    m: &mut IrModule,
    target: LayoutTarget,
    sink: &mut DiagnosticSink,
) -> Result<(), IrDiagnosticError> {
    let mut context = DllImportContext::default();
    let mut cursor = m.children(m.root())?.next();
    while let Some(id) = cursor {
        if m.require(id)?.op() == IrOp::Func
            && let Some(decoration) =
                m.find_decoration_matching(id, |op| op.main_op() == IrOp::DllImportDecoration)?
        {
            if m.children(id)?.next().is_some() {
                return Err(IrError::InvalidControlFlow.into());
            }
            if is_function_signature_valid_for_native_call(m, id, sink)? {
                // Natural layout caches belong to the declared types. Compute
                // them before opening the independent wrapper transaction.
                let size = std_call_argument_size(m, id, target)?;
                IrBuilder::new(m).transact(|b| context.process(b, id, decoration, size))?;
            }
        }
        cursor = m.require(id)?.next();
    }
    Ok(())
}
