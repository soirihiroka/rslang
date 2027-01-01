// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-inline.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    capability::CapabilityAtom,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule,
        SideEffectAnalysisOptions,
    },
    ir_clone::{IrCloneEnv, clone_inst, find_clone_for_operand},
    ir_insts_info::IrOp,
    ir_specialize_address_space::propagate,
    ir_specialize_function_call::SpecializationTarget,
    ir_specialize_resources::is_illegal_glsl_parameter_type,
    ir_ssa_simplification::{IrSimplificationOptions, simplify_ir},
    ir_util::{
        find_witness_table_entry, get_root_addr, has_generic_assembly_implementation,
        is_debug_info_inst, set_insert_before_ordinary_inst, struct_field_types,
    },
    legalize_types::is_resource_type,
    performance_profiler::PerformanceProfilerFuncRAIIContext,
    type_text_util::compile_target as t,
};
use std::collections::{HashMap, HashSet};

type ResultIr<T> = Result<T, IrError>;

#[derive(Clone, Copy)]
struct Site {
    call: InstId,
    callee: InstId,
    specialization: Option<(InstId, InstId)>,
}
fn arg(m: &IrModule, id: InstId, i: usize) -> ResultIr<InstId> {
    m.require(id)?.required_operand(i)
}
fn has(m: &IrModule, id: InstId, op: IrOp) -> ResultIr<bool> {
    Ok(m.find_decoration(id, op)?.is_some())
}
fn is(m: &IrModule, id: Option<InstId>, op: IrOp) -> ResultIr<bool> {
    Ok(
        m.match_through_attributed_type(id, |code| code.main_op() == op)?
            .is_some(),
    )
}
fn resolve(m: &mut IrModule, mut id: InstId) -> ResultIr<InstId> {
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    while is(m, Some(id), IrOp::LookupWitnessMethod)? {
        if !seen.insert(id) {
            return Err(IrError::CyclicDependency);
        }
        chain.push(id);
        id = arg(m, id, 0)?;
    }
    while let Some(lookup) = chain.pop() {
        let key = m.require(lookup)?.checked_operand(1)?;
        id = if let Some(table) =
            m.match_id_through_attributed_type(Some(id), |op| op == IrOp::WitnessTable)?
        {
            find_witness_table_entry(m, table, key)?.unwrap_or(lookup)
        } else {
            lookup
        };
    }
    Ok(id)
}
fn single_block(m: &IrModule, callee: InstId) -> ResultIr<Option<InstId>> {
    let mut blocks = m.children(callee)?;
    let Some(block) = blocks.next() else {
        return Ok(None);
    };
    Ok(
        (blocks.next().is_none() && is(m, m.block_terminator(block)?, IrOp::Return)?)
            .then_some(block),
    )
}
fn global_candidate(m: &mut IrModule, callee: InstId) -> ResultIr<bool> {
    let Some(block) = single_block(m, callee)? else {
        return Ok(false);
    };
    let end = m.block_terminator(block)?;
    let mut current = m.first_ordinary_inst(block)?;
    while current != end {
        let id = current.ok_or(IrError::InvalidControlFlow)?;
        current = m.require(id)?.next();
        if is_debug_info_inst(m, id)? {
            continue;
        }
        if matches!(m.require(id)?.op(), IrOp::Var | IrOp::Load | IrOp::Store)
            || m.might_have_side_effects(id, SideEffectAnalysisOptions::None, None)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}
fn eligible(m: &mut IrModule, call: InstId) -> ResultIr<Option<Site>> {
    let Some(raw) = m.require(call)?.checked_operand(0)? else {
        return Ok(None);
    };
    let mut callee = resolve(m, raw)?;
    let mut specialization = None;
    if let Some(spec) =
        m.match_id_through_attributed_type(Some(callee), |op| op == IrOp::Specialize)?
    {
        let Some(generic) = m.find_specialized_generic(spec)? else {
            return Ok(None);
        };
        let Some(value) = m.generic_return_value(generic)? else {
            return Ok(None);
        };
        callee = value;
        specialization = Some((spec, generic));
    }
    let Some(callee) = m.match_id_through_attributed_type(Some(callee), |op| op == IrOp::Func)?
    else {
        return Ok(None);
    };
    let site = Site {
        call,
        callee,
        specialization,
    };
    if has(m, callee, IrOp::IntrinsicOpDecoration)? {
        return Ok(Some(site));
    }
    if has_generic_assembly_implementation(m, callee)? || !m.is_definition(callee)? {
        return Ok(None);
    }
    let parent = m.require(call)?.parent();
    let mut outer = parent;
    while let Some(p) = outer {
        if is(m, Some(p), IrOp::Expand)? {
            return Ok(None);
        }
        let node = m.require(p)?;
        if node.op().is_in(
            IrOp::FirstGlobalValueWithCode,
            IrOp::LastGlobalValueWithCode,
        ) {
            break;
        }
        outer = node.parent();
    }
    if !is(m, parent, IrOp::Block)? && !global_candidate(m, callee)? {
        return Ok(None);
    }
    Ok(Some(site))
}

fn debug_func(m: &IrModule, func: InstId) -> ResultIr<Option<InstId>> {
    match m.find_decoration(func, IrOp::DebugFuncDecoration)? {
        Some(decor) => m.require(decor)?.checked_operand(0),
        None => Ok(None),
    }
}
#[derive(Clone, Copy)]
struct DebugInfo {
    at: InstId,
    scope: InstId,
}

fn debug_chain(
    b: &mut IrBuilder<'_>,
    site: Site,
    env: &IrCloneEnv<'_>,
) -> ResultIr<Option<DebugInfo>> {
    let m = b.module();
    if !has(m, site.callee, IrOp::DebugLocationDecoration)? {
        return Ok(None);
    }
    let mut caller = match m.parent_func(site.call)? {
        Some(func) => debug_func(m, func)?,
        None => None,
    };
    let mut outer = None;
    let mut line = None;
    let mut found_scope = false;
    let mut prev = m.require(site.call)?.prev();
    while let Some(id) = prev {
        let inst = m.require(id)?;
        if !found_scope && inst.op() == IrOp::DebugNoScope {
            return Ok(None);
        }
        if !found_scope && inst.op() == IrOp::DebugScope {
            caller = inst.checked_operand(0)?;
            outer = if inst.operand_count() == 2 {
                inst.operand(1)
            } else {
                None
            };
            found_scope = true;
        }
        if line.is_none() && inst.op() == IrOp::DebugLine {
            line = Some(id);
        }
        if found_scope && line.is_some() {
            break;
        }
        prev = inst.prev();
    }
    let (Some(line), Some(caller), Some(callee)) = (line, caller, debug_func(m, site.callee)?)
    else {
        return Ok(None);
    };
    let (l, c, file) = (arg(m, line, 1)?, arg(m, line, 3)?, arg(m, line, 0)?);
    b.set_insert_after(site.call)?;
    b.emit_debug_scope(caller, outer)?;
    b.set_insert_location(InsertLocation::Before(site.call));
    let at = b.emit_debug_inlined_at(l, c, file, caller, outer)?;
    Ok(find_clone_for_operand(Some(env), Some(callee)).map(|scope| DebugInfo { at, scope }))
}

fn patch_scope(b: &mut IrBuilder<'_>, id: InstId, at: InstId) -> ResultIr<()> {
    let inst = b.module().require(id)?;
    if inst.operand_count() == 2 && inst.operand(1).is_some() {
        return Ok(());
    }
    let loc = inst.source_loc;
    let scope = inst.required_operand(0)?;
    b.set_insert_location(InsertLocation::Before(id));
    let new = b.emit_debug_scope(scope, Some(at))?;
    b.set_inst_source_loc(new, loc)?;
    b.retire_siblings(&[id])
}
fn patch_chain(b: &mut IrBuilder<'_>, id: InstId, at: InstId) -> ResultIr<()> {
    let inst = b.module().require(id)?;
    if inst.operand_count() == 5 {
        return Ok(());
    }
    let (line, col, file, scope) = (
        inst.required_operand(0)?,
        inst.required_operand(1)?,
        inst.required_operand(2)?,
        inst.required_operand(3)?,
    );
    b.set_insert_after(id)?;
    let new = b.emit_debug_inlined_at(line, col, file, scope, Some(at))?;
    b.replace_uses(id, new)?;
    b.retire_siblings(&[id])
}
fn set_loc(b: &mut IrBuilder<'_>, site: Site, src: InstId, dest: InstId) -> ResultIr<()> {
    let loc = b.module().require(site.call)?.source_loc;
    let loc = if loc.is_valid() {
        loc
    } else {
        b.module().require(src)?.source_loc
    };
    b.set_inst_source_loc(dest, loc)
}
fn copy_inst(
    b: &mut IrBuilder<'_>,
    site: Site,
    env: &mut IrCloneEnv<'_>,
    id: InstId,
) -> ResultIr<InstId> {
    let new = clone_inst(env, b, id)?.ok_or(IrError::InvalidInstruction)?;
    set_loc(b, site, id, new)?;
    Ok(new)
}
fn outside_body(m: &IrModule, call: InstId) -> ResultIr<bool> {
    let mut parent = m.require(call)?.parent();
    while let Some(id) = parent {
        let node = m.require(id)?;
        if node.op().is_in(
            IrOp::FirstGlobalValueWithCode,
            IrOp::LastGlobalValueWithCode,
        ) {
            return Ok(node.op() == IrOp::Generic);
        }
        parent = node.parent();
    }
    Ok(true)
}

fn single_body(
    b: &mut IrBuilder<'_>,
    site: Site,
    env: &mut IrCloneEnv<'_>,
    block: InstId,
    debug: Option<DebugInfo>,
) -> ResultIr<Option<InstId>> {
    let start = InsertLocation::Before(site.call);
    b.set_insert_location(start);
    if let Some(d) = debug {
        b.emit_debug_scope(d.scope, Some(d.at))?;
    }
    let outer = outside_body(b.module(), site.call)?;
    assert!(!outer || debug.is_none());
    let mut result = None;
    let mut chains = Vec::new();
    let body = b.module().children(block)?.collect::<Vec<_>>();
    for id in body {
        if outer && is_debug_info_inst(b.module(), id)? {
            continue;
        }
        let inst = b.module().require(id)?;
        match inst.op() {
            IrOp::Param => (),
            IrOp::Return => {
                assert!(result.is_none());
                result = find_clone_for_operand(Some(env), inst.checked_operand(0)?);
            }
            op => {
                let new = copy_inst(b, site, env, id)?;
                if let Some(d) = debug {
                    if op == IrOp::DebugScope {
                        patch_scope(b, new, d.at)?;
                        b.set_insert_location(start);
                    } else if op == IrOp::DebugInlinedAt {
                        chains.push(new);
                    }
                }
            }
        }
    }
    if let Some(d) = debug {
        for id in chains {
            patch_chain(b, id, d.at)?;
        }
    }
    Ok(result)
}

fn multiple_body(
    b: &mut IrBuilder<'_>,
    site: Site,
    env: &mut IrCloneEnv<'_>,
    debug: Option<DebugInfo>,
) -> ResultIr<Option<InstId>> {
    let call = site.call;
    let node = b.module().require(call)?;
    let caller = node.parent().ok_or(IrError::InvalidControlFlow)?;
    let first = node.next().ok_or(IrError::InvalidControlFlow)?;
    let loc = b.module().require(first)?.source_loc;
    let result_type = b.module().data_type(call)?.ok_or(IrError::InvalidPayload)?;
    let function = b
        .module()
        .require(caller)?
        .parent()
        .ok_or(IrError::InvalidControlFlow)?;
    b.set_insert_location(InsertLocation::AtEnd(function));
    let after = b.create_block()?;
    b.insert_with_undo(after, InsertLocation::After(caller))?;
    b.set_inst_source_loc(after, loc)?;
    b.set_insert_location(InsertLocation::AtEnd(after));
    let result = if b.module().require(result_type)?.op() != IrOp::VoidType {
        Some(b.emit_param(Some(result_type))?)
    } else {
        None
    };
    let mut current = Some(first);
    while let Some(id) = current {
        current = b.module().require(id)?.next();
        b.insert_with_undo(id, InsertLocation::AtEnd(after))?;
    }
    // Establish every block binding before cloning any forward edge.
    let blocks = b.module().children(site.callee)?.collect::<Vec<_>>();
    let mut clones = Vec::new();
    for &block in &blocks {
        let new = b.create_block()?;
        b.insert_with_undo(new, InsertLocation::Before(after))?;
        set_loc(b, site, block, new)?;
        env.set_replacement(block, Some(new));
        clones.push(new);
    }
    let entry = *clones.first().ok_or(IrError::InvalidControlFlow)?;
    b.set_insert_location(InsertLocation::AtEnd(caller));
    let branch = b.emit_loop(entry, after, entry, &[])?;
    set_loc(b, site, call, branch)?;
    for (block, &new) in blocks.into_iter().zip(&clones) {
        b.set_insert_location(InsertLocation::AtEnd(new));
        let body = b.module().children(block)?.collect::<Vec<_>>();
        for id in body {
            let inst = b.module().require(id)?;
            match inst.op() {
                IrOp::Param if new == entry => (),
                IrOp::Return => {
                    let args = [find_clone_for_operand(Some(env), inst.checked_operand(0)?)];
                    let branch = b.emit_branch(after, &args[..usize::from(result.is_some())])?;
                    set_loc(b, site, id, branch)?;
                }
                _ => {
                    copy_inst(b, site, env, id)?;
                }
            }
        }
    }
    if let Some(d) = debug {
        for block in clones {
            let first = b
                .module()
                .first_ordinary_inst(block)?
                .ok_or(IrError::InvalidControlFlow)?;
            set_insert_before_ordinary_inst(b, first)?;
            b.emit_debug_scope(d.scope, Some(d.at))?;
            let mut scopes = Vec::new();
            let mut chains = Vec::new();
            for id in b.module().children(block)? {
                match b.module().require(id)?.op() {
                    IrOp::DebugScope => scopes.push(id),
                    IrOp::DebugInlinedAt => chains.push(id),
                    _ => (),
                }
            }
            for id in scopes {
                patch_scope(b, id, d.at)?;
            }
            for id in chains {
                patch_chain(b, id, d.at)?;
            }
        }
    }
    Ok(result)
}

fn bind(m: &IrModule, env: &mut IrCloneEnv<'_>, func: InstId, application: InstId) -> ResultIr<()> {
    let mut args = m.require(application)?.operands().skip(1);
    for p in m.entry_params(func)? {
        env.set_replacement(p, args.next().ok_or(IrError::InvalidOperand)?);
    }
    if args.next().is_some() {
        return Err(IrError::InvalidOperand);
    }
    Ok(())
}

fn expand(b: &mut IrBuilder<'_>, site: Site) -> ResultIr<()> {
    let Site {
        call,
        callee,
        specialization,
    } = site;
    b.set_insert_location(InsertLocation::Before(call));
    let m = b.module();
    if let Some(decor) = m.find_decoration(callee, IrOp::IntrinsicOpDecoration)? {
        let op = IrOp::from_raw(m.int_value(arg(m, decor, 0)?)? as i32);
        let new = if op == IrOp::Nop {
            arg(m, call, 1)?
        } else {
            let inst = m.require(call)?;
            let args = inst.operands().skip(1).collect::<Vec<_>>();
            b.emit_inst(op, inst.full_type(), &args)?
        };
        b.replace_uses(call, new)?;
        return b.retire_siblings(&[call]);
    }
    let mut env = IrCloneEnv::default();
    if let Some((spec, generic)) = specialization {
        bind(b.module(), &mut env, generic, spec)?;
        let first = b
            .module()
            .children(generic)?
            .next()
            .ok_or(IrError::InvalidControlFlow)?;
        assert!(b.module().require(first)?.next().is_none());
        let body = b.module().children(first)?.collect::<Vec<_>>();
        for id in body {
            if id != callee && !is(b.module(), Some(id), IrOp::Return)? {
                clone_inst(&mut env, b, id)?;
            }
        }
    }
    bind(b.module(), &mut env, callee, call)?;
    let debug = debug_chain(b, site, &env)?;
    let m = b.module();
    let mut pointers = Vec::new();
    for id in m.require(call)?.operands().skip(1).flatten() {
        if m.match_through_attributed_type(m.data_type(id)?, |op| {
            op.is_in(IrOp::FirstPtrTypeBase, IrOp::LastPtrTypeBase)
        })?
        .is_some()
        {
            pointers.push(id);
        }
    }
    let ret = if let Some(block) = single_block(b.module(), callee)? {
        single_body(b, site, &mut env, block, debug)?
    } else {
        multiple_body(b, site, &mut env, debug)?
    };
    // A replaced debug scope may have been the last insertion anchor.
    b.set_insert_location(InsertLocation::Before(call));
    let result = match ret {
        Some(id) => id,
        None => b.get_void_value(None)?,
    };
    b.replace_uses(call, result)?;
    b.retire_siblings(&[call])?;
    b.with_fresh_context(|b| propagate(b, pointers))
}

fn nondefault_matrix(m: &IrModule, ty: InstId, layout: i32) -> ResultIr<bool> {
    let mut pending = vec![ty];
    let mut visited = HashSet::new();
    while let Some(id) = pending.pop() {
        let Some(id) = m.unwrap_attributed_type(Some(id))? else {
            continue;
        };
        if !visited.insert(id) {
            continue;
        }
        match m.require(id)?.op() {
            IrOp::MatrixType => {
                if m.int_value(arg(m, id, 3)?)? != i64::from(layout) {
                    return Ok(true);
                }
            }
            IrOp::ArrayType | IrOp::UnsizedArrayType => pending.push(arg(m, id, 0)?),
            IrOp::StructType => {
                for field in struct_field_types(m, id)? {
                    pending.extend(field?);
                }
            }
            _ => (),
        }
    }
    Ok(false)
}

fn requires_type(
    m: &IrModule,
    target: SpecializationTarget<'_>,
    callee: InstId,
    ty: InstId,
    value: Option<InstId>,
) -> ResultIr<bool> {
    let op = m.require(ty)?.op();
    if matches!(op, IrOp::OutParamType | IrOp::BorrowInOutParamType)
        && matches!(
            target.program.layout.target,
            t::HLSL | t::DXIL | t::DXIL_ASM
        )
    {
        let inner = arg(m, ty, 0)?;
        if m.match_through_attributed_type(Some(inner), |o| {
            o == IrOp::StructType || o.is_in(IrOp::FirstArrayTypeBase, IrOp::LastArrayTypeBase)
        })?
        .is_some()
            && nondefault_matrix(m, inner, target.options.matrix_layout_mode())?
        {
            return Ok(true);
        }
    }
    Ok(match op {
        IrOp::RefParamType => !has(m, callee, IrOp::NoRefInlineDecoration)?,
        IrOp::BorrowInParamType | IrOp::BorrowInOutParamType
            if target.program.emit_spirv_directly =>
        {
            let Some(value) = value else {
                return Ok(true);
            };
            let root = get_root_addr(m, value)?;
            !is(m, Some(root), IrOp::Var)? && !is(m, Some(root), IrOp::GlobalVar)?
        }
        IrOp::StringType | IrOp::NativeStringType => true,
        _ => false,
    })
}

fn typed(m: &IrModule, target: SpecializationTarget<'_>, site: Site) -> ResultIr<bool> {
    let callee = site.callee;
    if requires_type(
        m,
        target,
        callee,
        m.function_result_type(callee)?
            .ok_or(IrError::InvalidPayload)?,
        None,
    )? {
        return Ok(true);
    }
    let keep = target.program.emit_spirv_directly
        && has(m, callee, IrOp::NoInlineDecoration)?
        && target
            .capabilities
            .implies_atom(CapabilityAtom::lookup_exact(b"SPV_KHR_variable_pointers").unwrap());
    let call = m.require(site.call)?;
    let mut types = m.function_params(callee)?;
    for (i, param) in m.entry_params(callee)?.enumerate() {
        let ty = types.next().flatten().ok_or(IrError::InvalidPayload)?;
        if keep && is(m, m.rate(param)?, IrOp::GroupSharedRate)? {
            continue;
        }
        if requires_type(m, target, callee, ty, call.checked_operand(i + 1)?)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn pre_diff(m: &IrModule, site: Site, cache: &mut HashMap<InstId, bool>) -> ResultIr<bool> {
    let f = site.callee;
    if !has(m, f, IrOp::ForceInlineDecoration)? {
        return Ok(false);
    }
    for id in [Some(f), site.specialization.map(|(s, _)| s)]
        .into_iter()
        .flatten()
    {
        for edge in m.uses(id)? {
            if is(m, Some(edge.user), IrOp::Annotation)?
                && m.require(edge.user)?.checked_operand(0)? == Some(id)
            {
                return Ok(false);
            }
        }
    }
    if let Some(&result) = cache.get(&f) {
        return Ok(result);
    }
    for block in m.children(f)? {
        for id in m.children(block)? {
            if matches!(
                m.require(id)?.op(),
                IrOp::ForwardDifferentiate
                    | IrOp::BackwardDifferentiate
                    | IrOp::BackwardDifferentiatePrimal
                    | IrOp::BackwardDifferentiatePropagate
                    | IrOp::BackwardRemat
                    | IrOp::SPIRVAsm
            ) {
                cache.insert(f, false);
                return Ok(false);
            }
        }
    }
    cache.insert(f, true);
    Ok(true)
}

fn glsl(m: &IrModule, f: InstId) -> ResultIr<bool> {
    if is_resource_type(m, m.function_result_type(f)?)? {
        return Ok(true);
    }
    for p in m.entry_params(f)? {
        let ty = m.data_type(p)?;
        if is_illegal_glsl_parameter_type(m, ty)? {
            return Ok(true);
        }
        if let Some(out) = m.match_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstOutParamTypeBase, IrOp::LastOutParamTypeBase)
        })? && is_resource_type(m, out.checked_operand(0)?)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn intrinsic(m: &IrModule, f: InstId) -> ResultIr<bool> {
    let Some(f) = m.match_id_through_attributed_type(
        m.get_resolved_inst_for_decorations(Some(f), false)?,
        |op| op == IrOp::Func,
    )?
    else {
        return Ok(false);
    };
    let Some(block) = m.children(f)?.next() else {
        return Ok(false);
    };
    let end = m.block_terminator(block)?;
    if !is(m, end, IrOp::Return)? {
        return Ok(false);
    }
    let mut has_asm = false;
    let mut current = m.first_ordinary_inst(block)?;
    while current != end {
        let id = current.ok_or(IrError::InvalidControlFlow)?;
        let inst = m.require(id)?;
        match inst.op() {
            IrOp::SPIRVAsmOperandInst | IrOp::SPIRVAsm => has_asm = true,
            IrOp::Load | IrOp::LoadFromUninitializedMemory | IrOp::Swizzle | IrOp::Store => (),
            _ => return Ok(false),
        }
        current = inst.next();
    }
    Ok(has_asm)
}
enum Policy<'a> {
    Mandatory(Option<&'a mut HashSet<InstId>>),
    Force,
    BeforeDifferentiation(HashMap<InstId, bool>),
    Type(SpecializationTarget<'a>),
    Glsl,
    Intrinsic,
    Custom,
}
impl Policy<'_> {
    fn consider(&mut self, m: &mut IrModule, call: InstId) -> ResultIr<bool> {
        self.consider_with_builder(&mut IrBuilder::new(m), call)
    }

    fn consider_with_builder(&mut self, b: &mut IrBuilder<'_>, call: InstId) -> ResultIr<bool> {
        let m = b.module_mut();
        let Some(site) = eligible(m, call)? else {
            return Ok(false);
        };
        let callee = site.callee;
        let early = || -> ResultIr<bool> {
            Ok(has(m, callee, IrOp::IntrinsicOpDecoration)?
                || has(m, callee, IrOp::UnsafeForceInlineEarlyDecoration)?)
        };
        let take = match self {
            Self::Mandatory(_) => early()?,
            Self::Force => early()? || has(m, callee, IrOp::ForceInlineDecoration)?,
            Self::BeforeDifferentiation(cache) => early()? || pre_diff(m, site, cache)?,
            Self::Type(target) => typed(m, *target, site)?,
            Self::Glsl => glsl(m, callee)?,
            Self::Intrinsic => intrinsic(m, callee)?,
            Self::Custom => true,
        };
        if !take {
            return Ok(false);
        }
        let parent = m.parent_func(call)?;
        b.transact(|b| expand(b, site))?;
        if let Self::Mandatory(Some(modified)) = self
            && let Some(f) = parent
        {
            modified.insert(f);
        }
        Ok(true)
    }

    fn function(&mut self, m: &mut IrModule, func: InstId) -> ResultIr<bool> {
        let mut result = false;
        loop {
            let mut sites = Vec::new();
            for block in m.children(func)? {
                for id in m.children(block)? {
                    if is(m, Some(id), IrOp::Call)? {
                        sites.push(id);
                    }
                }
            }
            let mut changed = false;
            for call in sites {
                changed |= self.consider(m, call)?;
            }
            if !changed {
                return Ok(result);
            }
            result = true;
        }
    }

    fn walk(&mut self, m: &mut IrModule, root: InstId) -> ResultIr<bool> {
        let mut changed = false;
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if m.inst(id).is_none() {
                continue;
            }
            if is(m, Some(id), IrOp::Func)? {
                changed |= self.function(m, id)?;
            } else if is(m, Some(id), IrOp::Call)? && self.consider(m, id)? {
                // A direct call outside the function scan is visited for its
                // effects only. The pinned traversal omits it from changed.
                continue;
            }
            let first = stack.len();
            stack.extend(m.children(id)?);
            stack[first..].reverse();
        }
        Ok(changed)
    }
}

pub fn inline_call(m: &mut IrModule, call: InstId) -> ResultIr<bool> {
    inline_call_with_builder(&mut IrBuilder::new(m), call)
}

pub(crate) fn inline_call_with_builder(b: &mut IrBuilder<'_>, call: InstId) -> ResultIr<bool> {
    b.with_fresh_context(|b| Policy::Custom.consider_with_builder(b, call))
}
pub fn perform_mandatory_early_inlining(
    m: &mut IrModule,
    modified: Option<&mut HashSet<InstId>>,
) -> ResultIr<bool> {
    let _profile = PerformanceProfilerFuncRAIIContext::new(c"performMandatoryEarlyInlining");
    let root = m.root();
    Policy::Mandatory(modified).walk(m, root)
}
pub fn perform_type_inlining(m: &mut IrModule, target: SpecializationTarget<'_>) -> ResultIr<()> {
    let root = m.root();
    Policy::Type(target).walk(m, root)?;
    Ok(())
}
pub fn perform_force_inlining(m: &mut IrModule) -> ResultIr<()> {
    let _profile = PerformanceProfilerFuncRAIIContext::new(c"performForceInlining");
    let root = m.root();
    perform_force_inlining_in(m, root)?;
    Ok(())
}
pub fn perform_force_inlining_in(m: &mut IrModule, func: InstId) -> ResultIr<bool> {
    Policy::Force.walk(m, func)
}
pub fn perform_pre_auto_diff_force_inlining(m: &mut IrModule) -> ResultIr<bool> {
    let root = m.root();
    perform_pre_auto_diff_force_inlining_in(m, root)
}
pub fn perform_pre_auto_diff_force_inlining_in(m: &mut IrModule, func: InstId) -> ResultIr<bool> {
    Policy::BeforeDifferentiation(HashMap::new()).walk(m, func)
}
pub fn perform_glsl_resource_return_function_inlining(
    m: &mut IrModule,
    target: SpecializationTarget<'_>,
) -> Result<(), IrDiagnosticError> {
    loop {
        let root = m.root();
        let changed = Policy::Glsl.walk(m, root)?;
        simplify_ir(
            m,
            None,
            IrSimplificationOptions::fast(Some(target.options)),
            None,
        )?;
        if !changed {
            return Ok(());
        }
    }
}
pub fn perform_intrinsic_function_inlining(m: &mut IrModule) -> ResultIr<()> {
    let root = m.root();
    while Policy::Intrinsic.walk(m, root)? {}
    Ok(())
}
