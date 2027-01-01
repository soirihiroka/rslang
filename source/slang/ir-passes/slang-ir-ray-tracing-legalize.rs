// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-ray-tracing-legalize.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::CapabilitySet,
    ir::{
        InsertLocation, InstId, IrBuilder, IrError, IrModule, LayoutResourceKind, UseId, UseSlot,
    },
    ir_insts_info::IrOp,
    ir_layout::is_d3d_target,
    ir_missing_return::is_khronos_target,
    ir_util::{
        KnownBuiltinDeclName as Builtin, find_var_layout, get_builtin_func_enum, is_empty_type,
        struct_field_ids,
    },
    profile::{Profile, ProfileFamily, ProfileVersion, Stage},
};
use spirv::Op;
use std::collections::HashMap;
type ResultIr<T> = Result<T, IrError>;

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
enum Role {
    Ray,
    Callable,
    Hit,
}
impl Role {
    fn type_name(self) -> &'static [u8] {
        match self {
            Self::Ray => b"RayPayload_t",
            Self::Callable => b"ForceVarIntoStructTemporarily_t",
            Self::Hit => b"HitAttributes_t",
        }
    }
    fn temporary_name(self) -> &'static [u8] {
        match self {
            Self::Ray => b"rayPayload",
            Self::Callable => b"forceVarIntoStructTemporarily",
            Self::Hit => b"hitAttributes",
        }
    }
}
fn arg(m: &IrModule, id: InstId, index: usize) -> ResultIr<InstId> {
    m.require(id)?.required_operand(index)
}
fn data(m: &IrModule, id: InstId) -> ResultIr<InstId> {
    m.data_type(id)?.ok_or(IrError::InvalidPayload)
}
fn pointer(m: &IrModule, id: InstId) -> ResultIr<Option<InstId>> {
    m.match_id_through_attributed_type(m.data_type(id)?, |op| {
        op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
    })
}
fn pointee(m: &IrModule, id: InstId) -> ResultIr<InstId> {
    arg(m, pointer(m, id)?.ok_or(IrError::InvalidPayload)?, 0)
}
fn set(b: &mut IrBuilder<'_>, user: InstId, slot: usize, new: InstId) -> ResultIr<()> {
    b.replace_operand(
        UseId {
            user,
            slot: UseSlot::Operand(slot as u32),
        },
        Some(new),
    )?;
    Ok(())
}
fn has(m: &IrModule, id: InstId, op: IrOp) -> ResultIr<bool> {
    Ok(m.find_decoration(id, op)?.is_some())
}
fn structure(m: &IrModule, ty: InstId) -> ResultIr<Option<InstId>> {
    m.match_id_through_attributed_type(Some(ty), |op| op == IrOp::StructType)
}
fn needs_wrapper(m: &IrModule, ty: InstId) -> ResultIr<bool> {
    Ok(structure(m, ty)?.is_none() && !is_empty_type(m, ty)?)
}
fn mark(b: &mut IrBuilder<'_>, ty: InstId) -> ResultIr<()> {
    if !has(b.module(), ty, IrOp::RayPayloadDecoration)? {
        b.add_decoration(ty, IrOp::RayPayloadDecoration, &[])?;
    }
    Ok(())
}
fn access(b: &mut IrBuilder<'_>, key: InstId) -> ResultIr<()> {
    let read = IrOp::StageReadAccessDecoration;
    let write = IrOp::StageWriteAccessDecoration;
    let has_read = has(b.module(), key, read)?;
    let has_write = has(b.module(), key, write)?;
    if has_read && has_write {
        return Ok(());
    }
    let names = [b"caller".as_slice(), b"anyhit", b"closesthit", b"miss"];
    let mut stages = [None; 4];
    for (dst, name) in stages.iter_mut().zip(names) {
        *dst = Some(b.get_string_value(name)?);
    }
    if !has_read {
        b.add_decoration(key, read, &stages)?;
    }
    if !has_write {
        b.add_decoration(key, write, &stages)?;
    }
    Ok(())
}
fn payload_slot(m: &IrModule, id: InstId) -> ResultIr<Option<(usize, Role)>> {
    let Some(word) = m.spirv_assembly_opcode_word(id)? else {
        return Ok(None);
    };
    let slot = match Op::from_u32(word) {
        Some(Op::TraceRayKHR) => 11,
        Some(Op::ExecuteCallableKHR) => return Ok(Some((2, Role::Callable))),
        Some(
            Op::TraceRayMotionNV
            | Op::HitObjectTraceRayNV
            | Op::HitObjectTraceRayEXT
            | Op::HitObjectTraceReorderExecuteEXT,
        ) => 12,
        Some(
            Op::HitObjectTraceRayMotionNV
            | Op::HitObjectTraceRayMotionEXT
            | Op::HitObjectTraceMotionReorderExecuteEXT,
        ) => 13,
        Some(
            Op::HitObjectExecuteShaderNV
            | Op::HitObjectExecuteShaderEXT
            | Op::HitObjectReorderExecuteShaderEXT,
        ) => 2,
        _ => return Ok(None),
    };
    Ok(Some((slot, Role::Ray)))
}
struct Context<'a> {
    d3d: bool,
    caps: &'a CapabilitySet,
    dummy: HashMap<Role, InstId>,
    globals: HashMap<InstId, InstId>,
    wrappers: HashMap<(Role, InstId), (InstId, InstId)>,
}
fn record(
    b: &mut IrBuilder<'_>,
    name: &[u8],
    field: &[u8],
    ty: Option<InstId>,
    ray: bool,
) -> ResultIr<(InstId, InstId)> {
    let root = b.module().root();
    b.with_insert_location(InsertLocation::AtEnd(root), |b| {
        let record = b.create_struct_type()?;
        b.add_name_hint_decoration(record, name)?;
        let key = b.create_struct_key()?;
        b.add_name_hint_decoration(key, field)?;
        let ty = match ty {
            Some(ty) => ty,
            None => b.get_type(IrOp::UIntType, &[])?,
        };
        b.create_struct_field(Some(record), key, ty)?;
        if ray {
            mark(b, record)?;
        }
        Ok((record, key))
    })
}
impl Context<'_> {
    fn dummy(&mut self, b: &mut IrBuilder<'_>, role: Role) -> ResultIr<InstId> {
        if let Some(&id) = self.dummy.get(&role) {
            return Ok(id);
        }
        let name: &[u8] = match role {
            Role::Ray => b"DummyRayPayload",
            Role::Callable => b"DummyCallablePayload",
            Role::Hit => unreachable!(),
        };
        let (ty, _) = record(
            b,
            name,
            b"_slang_dummy",
            None,
            role == Role::Ray && self.d3d,
        )?;
        self.dummy.insert(role, ty);
        Ok(ty)
    }
    fn wrapper(
        &mut self,
        b: &mut IrBuilder<'_>,
        role: Role,
        ty: InstId,
    ) -> ResultIr<(InstId, InstId)> {
        if let Some(&pair) = self.wrappers.get(&(role, ty)) {
            return Ok(pair);
        }
        let pair = record(b, role.type_name(), b"data", Some(ty), role == Role::Ray)?;
        self.wrappers.insert((role, ty), pair);
        Ok(pair)
    }
    fn temporary(
        &mut self,
        b: &mut IrBuilder<'_>,
        call: InstId,
        logical: InstId,
        role: Role,
    ) -> ResultIr<InstId> {
        let value = pointee(b.module(), logical)?;
        assert!(needs_wrapper(b.module(), value)?);
        let (ty, key) = self.wrapper(b, role, value)?;
        b.with_insert_location(InsertLocation::Before(call), |b| {
            let var = b.emit_var(ty, None)?;
            b.add_name_hint_decoration(var, role.temporary_name())?;
            let ptr = b.get_type(IrOp::PtrType, &[Some(value)])?;
            let data = b.emit_field_address_as(ptr, var, key)?;
            let input = b.emit_load(logical)?;
            b.emit_store(data, input)?;
            if role != Role::Hit {
                b.set_insert_after(call)?;
                let output = b.emit_load(data)?;
                b.emit_store(logical, output)?;
            }
            Ok(var)
        })
    }

    fn replace_native(
        &self,
        b: &mut IrBuilder<'_>,
        call: InstId,
        slot: usize,
        new: InstId,
    ) -> ResultIr<()> {
        let m = b.module();
        let f = arg(m, call, 0)?;
        assert!(m.find_target_intrinsic_definition(f, self.caps)?.is_some());
        let p = m
            .entry_params(f)?
            .nth(slot - 1)
            .ok_or(IrError::InvalidOperand)?;
        let ty = if let Some(ptr) = pointer(m, new)? {
            let value = arg(m, ptr, 0)?;
            let template = pointer(m, p)?.ok_or(IrError::InvalidPayload)?;
            b.get_pointer_type_with_address_space(value, template)?
        } else {
            m.require(new)?.full_type().ok_or(IrError::InvalidPayload)?
        };
        b.set_full_type(p, ty)?;
        b.fix_up_func_type(f)?;
        set(b, call, slot, new)
    }
    fn dummy_arg(&mut self, b: &mut IrBuilder<'_>, call: InstId, role: Role) -> ResultIr<InstId> {
        let ty = self.dummy(b, role)?;
        b.with_insert_location(InsertLocation::Before(call), |b| b.emit_var(ty, None))
    }
    fn d3d_call(&mut self, b: &mut IrBuilder<'_>, call: InstId) -> ResultIr<()> {
        let m = b.module();
        let count = m.require(call)?.operand_count() as usize;
        match get_builtin_func_enum(m, arg(m, call, 0)?)? {
            Builtin::CallShader => {
                assert_eq!(count, 3);
                let payload = arg(m, call, 2)?;
                let ty = pointee(m, payload)?;
                let new = if is_empty_type(m, ty)? {
                    self.dummy_arg(b, call, Role::Callable)?
                } else if needs_wrapper(m, ty)? {
                    self.temporary(b, call, payload, Role::Callable)?
                } else {
                    return Ok(());
                };
                return self.replace_native(b, call, 2, new);
            }
            Builtin::ReportHit => {
                assert_eq!(count, 4);
                let attrs = arg(m, call, 3)?;
                let ty = data(m, attrs)?;
                if needs_wrapper(m, ty)? {
                    let (record, _) = self.wrapper(b, Role::Hit, ty)?;
                    let new = b.with_insert_location(InsertLocation::Before(call), |b| {
                        b.emit_make_struct(Some(record), &[Some(attrs)])
                    })?;
                    self.replace_native(b, call, 3, new)?;
                }
                return Ok(());
            }
            _ => (),
        }
        for slot in 1..count {
            let m = b.module();
            let marker = m.require(arg(m, call, slot)?)?;
            let role = match marker.op() {
                IrOp::ForceVarIntoRayPayloadStructTemporarily => Role::Ray,
                IrOp::ForceVarIntoStructTemporarily => Role::Callable,
                _ => continue,
            };
            let logical = marker.required_operand(0)?;
            let value = pointee(m, logical)?;
            if role == Role::Ray && is_empty_type(m, value)? {
                let dummy = self.dummy_arg(b, call, role)?;
                self.replace_native(b, call, slot, dummy)?;
            } else if let Some(record) = structure(m, value)? {
                self.replace_native(b, call, slot, logical)?;
                if role == Role::Ray {
                    mark(b, record)?;
                }
            } else {
                let temporary = self.temporary(b, call, logical, role)?;
                self.replace_native(b, call, slot, temporary)?;
            }
        }
        Ok(())
    }
    fn separate(&mut self, b: &mut IrBuilder<'_>, global: InstId) -> ResultIr<()> {
        let m = b.module();
        let role = if has(m, global, IrOp::VulkanRayPayloadDecoration)?
            || has(m, global, IrOp::VulkanRayPayloadInDecoration)?
        {
            Role::Ray
        } else if has(m, global, IrOp::VulkanCallablePayloadDecoration)?
            || has(m, global, IrOp::VulkanCallablePayloadInDecoration)?
        {
            Role::Callable
        } else {
            return Ok(());
        };
        let ptr = pointer(m, global)?.ok_or(IrError::InvalidPayload)?;
        if !is_empty_type(m, arg(m, ptr, 0)?)? {
            return Ok(());
        }
        let ty = self.dummy(b, role)?;
        let physical =
            b.with_insert_location(InsertLocation::Before(global), |b| -> ResultIr<_> {
                let p = b.create_global_var(ty, None)?;
                let full = b.get_pointer_type_with_address_space(ty, ptr)?;
                b.set_full_type(p, full)?;
                b.transfer_decorations(global, p)?;
                Ok(p)
            })?;
        self.globals.insert(global, physical);
        b.traverse_uses(global, |b, edge| {
            if b.module().require(edge.user)?.op() == IrOp::DependsOnDecoration {
                b.replace_operand(edge, Some(physical))?;
            }
            Ok(())
        })
    }
    fn khronos(&mut self, b: &mut IrBuilder<'_>, id: InstId) -> ResultIr<()> {
        let m = b.module();
        match m.require(id)?.op() {
            IrOp::GetVulkanRayTracingPayloadLocation => {
                if let Some(&physical) = self.globals.get(&arg(m, id, 0)?) {
                    set(b, id, 0, physical)?;
                }
                return Ok(());
            }
            IrOp::SPIRVAsmInst => (),
            _ => return Ok(()),
        }
        let Some((slot, role)) = payload_slot(m, id)? else {
            return Ok(());
        };
        let Some(operand) = m
            .match_through_attributed_type(m.require(id)?.checked_operand(slot)?, |op| {
                op == IrOp::SPIRVAsmOperandInst
            })?
        else {
            return Ok(());
        };
        let logical = operand.required_operand(0)?;
        let Some(ptr) = pointer(m, logical)? else {
            return Ok(());
        };
        if !is_empty_type(m, arg(m, ptr, 0)?)? {
            return Ok(());
        }
        let physical = if let Some(&existing) = self.globals.get(&logical) {
            existing
        } else {
            let ty = self.dummy(b, role)?;
            let global = b.create_global_var(ty, None)?;
            let location = b.get_default_int_value(-1)?;
            let op = if role == Role::Ray {
                IrOp::VulkanRayPayloadDecoration
            } else {
                IrOp::VulkanCallablePayloadDecoration
            };
            b.add_decoration(global, op, &[Some(location)])?;
            global
        };
        let replacement = b.with_insert_location(InsertLocation::Before(id), |b| {
            b.emit_spirv_asm_operand_inst(physical)
        })?;
        set(b, id, slot, replacement)
    }

    fn replace_calls(
        &mut self,
        b: &mut IrBuilder<'_>,
        f: InstId,
        index: usize,
        role: Role,
        empty: bool,
    ) -> ResultIr<()> {
        let slot = index + 1;
        b.traverse_uses(f, |b, use_id| {
            let call = use_id.user;
            let node = b.module().require(call)?;
            if node.op() != IrOp::Call || node.checked_operand(0)? != Some(f) {
                return Ok(());
            }
            let new = if empty {
                self.dummy_arg(b, call, role)?
            } else {
                let old = node.required_operand(slot)?;
                self.temporary(b, call, old, role)?
            };
            set(b, call, slot, new)
        })
    }
    fn wrap(
        &mut self,
        b: &mut IrBuilder<'_>,
        f: InstId,
        p: InstId,
        index: usize,
        role: Role,
    ) -> ResultIr<()> {
        let m = b.module();
        let ptr = pointer(m, p)?.ok_or(IrError::InvalidPayload)?;
        let value = arg(m, ptr, 0)?;
        let (record, key) = self.wrapper(b, role, value)?;
        let new = b.get_pointer_type_with_address_space(record, ptr)?;
        b.set_full_type(p, new)?;
        b.fix_up_func_type(f)?;
        let first = entry_start(b.module(), p)?;
        let field = b.with_insert_location(InsertLocation::Before(first), |b| {
            let ty = b.get_type(IrOp::PtrType, &[Some(value)])?;
            b.emit_field_address_as(ty, p, key)
        })?;
        b.traverse_uses(p, |b, edge| {
            if edge.user != field {
                b.replace_operand(edge, Some(field))?;
            }
            Ok(())
        })?;
        self.replace_calls(b, f, index, role, false)
    }
    fn entry(&mut self, b: &mut IrBuilder<'_>, f: InstId) -> ResultIr<()> {
        let Some(profile) = b.module().entry_point_profile(f)? else {
            return Ok(());
        };
        let role = match profile.stage() {
            Stage::AnyHit | Stage::ClosestHit | Stage::Miss => Role::Ray,
            Stage::Callable => Role::Callable,
            _ => return Ok(()),
        };
        let params = b.module().entry_params(f)?.collect::<Vec<_>>();
        let mut first = None;
        let mut all_empty = true;
        for (i, p) in params.into_iter().enumerate() {
            let m = b.module();
            let hit = self.d3d
                && if let Some(layout) = find_var_layout(m, p)? {
                    m.var_layout_uses_resource_kind(layout, LayoutResourceKind::HitAttributes)?
                } else {
                    false
                };
            let Some(ptr) = m.match_id_through_attributed_type(m.data_type(p)?, |op| {
                if hit {
                    op.is_in(IrOp::FirstBorrowInParamType, IrOp::LastBorrowInParamType)
                } else {
                    op.is_in(IrOp::FirstOutParamTypeBase, IrOp::LastOutParamTypeBase)
                }
            })?
            else {
                continue;
            };
            let ty = arg(m, ptr, 0)?;
            if hit {
                if needs_wrapper(m, ty)? {
                    self.wrap(b, f, p, i, Role::Hit)?;
                }
                continue;
            }
            first.get_or_insert((i, p, ptr, ty));
            let empty = is_empty_type(m, ty)?;
            all_empty &= empty;
            if self.d3d {
                if let Some(record) = structure(m, ty)? {
                    if role == Role::Ray {
                        mark(b, record)?;
                    }
                } else if !empty {
                    self.wrap(b, f, p, i, role)?;
                }
            }
        }
        let Some((index, p, ptr, ty)) = first.filter(|_| all_empty) else {
            return Ok(());
        };
        let dummy = self.dummy(b, role)?;
        if self.d3d {
            let anchor = entry_start(b.module(), p)?;
            let local =
                b.with_insert_location(InsertLocation::Before(anchor), |b| b.emit_var(ty, None))?;
            b.replace_uses(p, local)?;
            let physical = b.get_pointer_type_with_address_space(dummy, ptr)?;
            b.set_full_type(p, physical)?;
            b.fix_up_func_type(f)?;
            self.replace_calls(b, f, index, role, true)?;
        } else {
            b.with_insert_location(InsertLocation::Before(f), |b| -> ResultIr<()> {
                let physical = b.create_global_var(dummy, None)?;
                b.add_name_hint_decoration(physical, b"incomingDummyPayload")?;
                let op = if role == Role::Ray {
                    IrOp::VulkanRayPayloadInDecoration
                } else {
                    IrOp::VulkanCallablePayloadInDecoration
                };
                let zero = b.get_default_int_value(0)?;
                b.add_decoration(physical, op, &[Some(zero)])?;
                b.add_decoration(f, IrOp::DependsOnDecoration, &[Some(physical)])?;
                Ok(())
            })?;
        }
        Ok(())
    }
    fn run(&mut self, b: &mut IrBuilder<'_>, profile: Profile) -> ResultIr<()> {
        let root = b.module().root();
        if !self.d3d {
            let globals = b.module().children(root)?.collect::<Vec<_>>();
            for global in globals {
                if b.module().require(global)?.op() == IrOp::GlobalVar {
                    self.separate(b, global)?;
                }
            }
        }
        let globals = b.module().children(root)?.collect::<Vec<_>>();
        for f in globals {
            if b.module().require(f)?.op() != IrOp::Func || !b.module().is_definition(f)? {
                continue;
            }
            let mut stack = b.module().children(f)?.collect::<Vec<_>>();
            stack.reverse();
            while let Some(id) = stack.pop() {
                if self.d3d {
                    if b.module().require(id)?.op() == IrOp::Call {
                        self.d3d_call(b, id)?;
                    }
                } else {
                    self.khronos(b, id)?;
                }
                let offset = stack.len();
                stack.extend(b.module().children(id)?);
                stack[offset..].reverse();
            }
            self.entry(b, f)?;
        }
        if self.d3d
            && profile.family() == ProfileFamily::DX
            && profile.version().raw() >= ProfileVersion::DX_6_7.raw()
        {
            let m = b.module();
            let mut keys = Vec::new();
            for ty in m.children(root)? {
                if m.require(ty)?.op() == IrOp::StructType
                    && has(m, ty, IrOp::RayPayloadDecoration)?
                {
                    for field in struct_field_ids(m, ty)? {
                        keys.push(arg(m, field?, 0)?);
                    }
                }
            }
            for key in keys {
                access(b, key)?;
            }
        }
        Ok(())
    }
}
fn entry_start(m: &IrModule, p: InstId) -> ResultIr<InstId> {
    let block = m.require(p)?.parent().ok_or(IrError::InvalidControlFlow)?;
    m.first_ordinary_inst(block)?
        .ok_or(IrError::InvalidControlFlow)
}
/// Use the effective target profile after target and program options have been resolved.
pub fn legalize_ray_tracing_payloads(
    m: &mut IrModule,
    target: i32,
    effective_profile: Profile,
    caps: &CapabilitySet,
) -> ResultIr<()> {
    let d3d = is_d3d_target(target);
    if !d3d && !is_khronos_target(target) {
        return Ok(());
    }
    IrBuilder::new(m).transact(|b| {
        Context {
            d3d,
            caps,
            dummy: HashMap::new(),
            globals: HashMap::new(),
            wrappers: HashMap::new(),
        }
        .run(b, effective_profile)
    })
}
