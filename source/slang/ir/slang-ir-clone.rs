// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir/slang-ir-clone.{h,cpp}
// at Slang 3024065830519bee5e45a13599ee5a6051edd90b.

use std::sync::{Arc, Mutex};

use indexmap::IndexMap;

use crate::{
    crypto::{DigestBuilder, Sha1},
    ir::{InsertLocation, InstId, InstPayload, IrBuilder, IrError, IrModule, UseId, UseSlot},
    ir_insts_info::{IrOp, get_ir_op_info},
    ir_util::{get_type_name_hint, linkage_decoration, linkage_name},
};

#[derive(Default)]
pub struct IrCloneEnv<'a> {
    map_old_val_to_new: Arc<Mutex<IndexMap<InstId, Option<InstId>>>>,
    pub parent: Option<&'a IrCloneEnv<'a>>,
    pub squash_children_mapping: bool,
}

impl IrCloneEnv<'_> {
    pub fn set_replacement(&mut self, old: InstId, new: Option<InstId>) {
        self.map_old_val_to_new.lock().unwrap().insert(old, new);
    }

    /// A present null binding shadows a parent entry.
    pub fn local_mapping(&self, old: InstId) -> Option<Option<InstId>> {
        self.map_old_val_to_new.lock().unwrap().get(&old).copied()
    }

    pub fn local_bindings(&self) -> Vec<(InstId, Option<InstId>)> {
        self.map_old_val_to_new
            .lock()
            .unwrap()
            .iter()
            .map(|(&key, &value)| (key, value))
            .collect()
    }

    pub fn remove_local_mapping(&mut self, old: InstId) -> Option<Option<InstId>> {
        self.map_old_val_to_new.lock().unwrap().swap_remove(&old)
    }

    /// Use this when a replacement must be undone with the builder's enclosing transaction.
    pub fn set_replacement_in(
        &mut self,
        builder: &mut IrBuilder<'_>,
        old: InstId,
        new: Option<InstId>,
    ) {
        let previous = self.map_old_val_to_new.lock().unwrap().insert(old, new);
        builder.record_clone_mapping(&self.map_old_val_to_new, old, previous);
    }

    fn register_clone(
        &mut self,
        builder: &mut IrBuilder<'_>,
        old: InstId,
        new: InstId,
    ) -> Result<(), IrError> {
        let mut entries = self.map_old_val_to_new.lock().unwrap();
        if entries.contains_key(&old) {
            return Err(IrError::DuplicateValue);
        }
        entries.insert(old, Some(new));
        builder.record_clone_mapping(&self.map_old_val_to_new, old, None);
        Ok(())
    }
}

pub fn look_up(mut env: Option<&IrCloneEnv<'_>>, old: InstId) -> Option<InstId> {
    while let Some(current) = env {
        if let Some(replacement) = current.local_mapping(old) {
            return replacement;
        }
        env = current.parent;
    }
    None
}

pub fn find_clone_for_operand(env: Option<&IrCloneEnv<'_>>, old: Option<InstId>) -> Option<InstId> {
    old.map(|old| look_up(env, old).unwrap_or(old))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ClonePair {
    old: InstId,
    new: InstId,
}

fn source_module<'a>(source: Option<&'a IrModule>, builder: &'a IrBuilder<'_>) -> &'a IrModule {
    source.unwrap_or_else(|| builder.module())
}

pub fn clone_inst_and_operands(
    env: &IrCloneEnv<'_>,
    builder: &mut IrBuilder<'_>,
    old: InstId,
) -> Result<InstId, IrError> {
    clone_inst_and_operands_from(None, env, builder, old)
}

pub fn clone_inst_and_operands_from(
    source: Option<&IrModule>,
    env: &IrCloneEnv<'_>,
    builder: &mut IrBuilder<'_>,
    old: InstId,
) -> Result<InstId, IrError> {
    builder.transact(|builder| {
        builder.with_ir_clone_origin(source, old, |builder| {
            let inst = source_module(source, builder).require(old)?;
            let mut ty = find_clone_for_operand(Some(env), inst.full_type());
            let op = inst.op();
            if op == IrOp::PtrLit {
                let InstPayload::Pointer(pointer) = inst.payload() else {
                    return Err(IrError::InvalidPayload);
                };
                return builder.get_pointer_literal(ty, *pointer);
            }
            if source_module(source, builder)
                .match_through_attributed_type(Some(old), |op| {
                    op.is_in(IrOp::FirstConstant, IrOp::LastConstant)
                })?
                .is_some()
            {
                return Err(IrError::InvalidInstruction);
            }
            let operands: Vec<_> = inst
                .operands()
                .map(|value| find_clone_for_operand(Some(env), value))
                .collect();
            let location = inst.source_loc;
            if let Some(ty_id) = ty
                && builder
                    .module()
                    .should_have_spec_const_rate(op, ty_id, &operands)?
            {
                ty = Some(builder.ensure_spec_const_rate(ty_id)?);
            }
            let cloned = builder.emit_inst(op, ty, &operands)?;
            builder.set_inst_source_loc(cloned, location)?;
            Ok(cloned)
        })
    })
}

fn clone_debug_scopes_for_func(
    source: Option<&IrModule>,
    env: &mut IrCloneEnv<'_>,
    builder: &mut IrBuilder<'_>,
    function: InstId,
) -> Result<(), IrError> {
    let module = source_module(source, builder);
    let Some(decoration) = module
        .find_decoration_matching(function, |op| op.main_op() == IrOp::DebugFuncDecoration)?
    else {
        return Ok(());
    };
    let root = module.require(decoration)?.required_operand(0)?;
    if look_up(Some(env), root).is_some() {
        return Ok(());
    }
    let mut scopes = vec![root];
    while let Some(scope) = scopes.pop() {
        if look_up(Some(env), scope).is_some() {
            return Err(IrError::DuplicateValue);
        }
        clone_inst_impl(source, env, builder, scope)?;
        let module = source_module(source, builder);
        for edge in module.uses(scope)? {
            if let Some(lexical) = module
                .match_id_through_attributed_type(Some(edge.user), |op| {
                    op.main_op() == IrOp::DebugLexicalBlock
                })?
                && module
                    .require(lexical)?
                    .operands()
                    .nth(3)
                    .ok_or(IrError::InvalidOperand)?
                    == Some(scope)
            {
                scopes.push(lexical);
            }
        }
    }
    Ok(())
}

fn get_specialized_linkage_name(module: &IrModule, spec: InstId) -> Result<String, IrError> {
    let mut digest = DigestBuilder::<Sha1>::default();
    let mut hint = Vec::new();
    for arg in module.require(spec)?.operands().skip(1) {
        let arg = arg.ok_or(IrError::InvalidOperand)?;
        if let Some(linkage) = linkage_decoration(module, arg)? {
            digest.append(linkage_name(module, linkage)?);
        } else {
            hint.clear();
            get_type_name_hint(module, Some(arg), &mut hint)?;
            digest.append(&hint);
        }
    }
    Ok(digest.finalize().to_string())
}

fn specialize_linkage_decoration(
    source: Option<&IrModule>,
    builder: &mut IrBuilder<'_>,
    target: InstId,
    old_spec: InstId,
) -> Result<(), IrError> {
    let module = source_module(source, builder);
    let base = module
        .require(old_spec)?
        .operands()
        .next()
        .ok_or(IrError::InvalidOperand)?;
    let Some(generic) =
        module.match_id_through_attributed_type(base, |op| op.main_op() == IrOp::Generic)?
    else {
        return Ok(());
    };
    let Some(linkage) = linkage_decoration(module, generic)? else {
        return Ok(());
    };
    let op = if module.require(linkage)?.op().main_op() == IrOp::ExportDecoration {
        IrOp::ExportDecoration
    } else {
        IrOp::ImportDecoration
    };
    let mut name = linkage_name(module, linkage)?.to_vec();
    name.push(b'G');
    let specialized = builder
        .module()
        .match_id_through_attributed_type(Some(target), |op| op.main_op() == IrOp::Specialize)?;
    let digest = match specialized {
        Some(new_spec) => get_specialized_linkage_name(builder.module(), new_spec)?,
        None => get_specialized_linkage_name(module, old_spec)?,
    };
    name.extend_from_slice(digest.as_bytes());

    let symbol = builder.get_string_value(&name)?;
    if let Some(previous) = linkage_decoration(builder.module(), target)? {
        builder.set_use_exact(
            UseId {
                user: previous,
                slot: UseSlot::Operand(0),
            },
            Some(symbol),
        )?;
    } else {
        builder.add_decoration(target, op, &[Some(symbol)])?;
    }
    Ok(())
}

enum ClonePhase {
    Children(ClonePair),
    Finalize(ClonePair, Vec<ClonePair>),
}

fn clone_children_impl(
    source: Option<&IrModule>,
    env: &mut IrCloneEnv<'_>,
    builder: &mut IrBuilder<'_>,
    pair: ClonePair,
) -> Result<(), IrError> {
    let mut pending = vec![ClonePhase::Children(pair)];
    while let Some(phase) = pending.pop() {
        builder.with_fresh_context(|builder| -> Result<(), IrError> {
            match phase {
                ClonePhase::Children(pair) => {
                    builder.module().require(pair.new)?;
                    if let Some(function) = source_module(source, builder)
                        .match_id_through_attributed_type(Some(pair.old), |op| {
                            op.main_op() == IrOp::Func
                        })?
                    {
                        builder.set_insert_location(InsertLocation::Before(pair.new));
                        clone_debug_scopes_for_func(source, env, builder, function)?;
                    }
                    let first = builder.module().children(pair.new)?.next();
                    builder.set_insert_location(
                        first.map_or(InsertLocation::AtEnd(pair.new), InsertLocation::Before),
                    );
                    let mut children = Vec::new();
                    let mut params = Vec::new();
                    let old_children: Vec<_> = source_module(source, builder)
                        .decorations_and_children(pair.old)?
                        .collect();
                    for old in old_children {
                        if look_up(Some(env), old).is_some() {
                            continue;
                        }
                        let module = source_module(source, builder);
                        let inst = module.require(old)?;
                        let is_name_hint = |op: IrOp| op.main_op() == IrOp::NameHintDecoration;
                        if module
                            .match_through_attributed_type(Some(old), is_name_hint)?
                            .is_some()
                            && builder
                                .module()
                                .find_decoration_matching(pair.new, is_name_hint)?
                                .is_some()
                        {
                            continue;
                        }
                        let is_param = inst.op() == IrOp::Param;
                        let has_children = inst.first_decoration_or_child().is_some();
                        let new = if is_param {
                            builder.emit_param(None)?
                        } else {
                            clone_inst_and_operands_from(source, env, builder, old)?
                        };
                        env.register_clone(builder, old, new)?;
                        if is_param {
                            params.push(ClonePair { old, new });
                        }
                        if has_children {
                            children.push(ClonePair { old, new });
                        }
                    }
                    pending.push(ClonePhase::Finalize(pair, params));
                    pending.extend(children.into_iter().rev().map(ClonePhase::Children));
                    Ok(())
                }
                ClonePhase::Finalize(pair, params) => {
                    for param in params {
                        let inst = source_module(source, builder).require(param.old)?;
                        let ty = find_clone_for_operand(Some(env), inst.full_type());
                        let location = inst.source_loc;
                        builder.set_use_exact(
                            UseId {
                                user: param.new,
                                slot: UseSlot::FullType,
                            },
                            ty,
                        )?;
                        builder.set_inst_source_loc(param.new, location)?;
                    }
                    if let Some(spec) = source_module(source, builder)
                        .match_id_through_attributed_type(Some(pair.old), |op| {
                            op.main_op() == IrOp::Specialize
                        })?
                    {
                        specialize_linkage_decoration(source, builder, pair.new, spec)?;
                    }
                    Ok(())
                }
            }
        })?;
    }
    Ok(())
}

fn clone_children_with_scope(
    source: Option<&IrModule>,
    env: &mut IrCloneEnv<'_>,
    builder: &mut IrBuilder<'_>,
    pair: ClonePair,
) -> Result<(), IrError> {
    if env.squash_children_mapping {
        clone_children_impl(source, env, builder, pair)
    } else {
        let mut local = IrCloneEnv {
            parent: Some(env),
            ..IrCloneEnv::default()
        };
        clone_children_impl(source, &mut local, builder, pair)
    }
}

pub fn clone_inst_decorations_and_children(
    env: &mut IrCloneEnv<'_>,
    module: &mut IrModule,
    old: InstId,
    new: InstId,
) -> Result<(), IrError> {
    clone_inst_decorations_and_children_from(None, env, &mut IrBuilder::new(module), old, new)
}

pub fn clone_inst_decorations_and_children_from(
    source: Option<&IrModule>,
    env: &mut IrCloneEnv<'_>,
    builder: &mut IrBuilder<'_>,
    old: InstId,
    new: InstId,
) -> Result<(), IrError> {
    builder
        .transact(|builder| clone_children_with_scope(source, env, builder, ClonePair { old, new }))
}

fn clone_inst_impl(
    source: Option<&IrModule>,
    env: &mut IrCloneEnv<'_>,
    builder: &mut IrBuilder<'_>,
    old: InstId,
) -> Result<Option<InstId>, IrError> {
    if let Some(replacement) = env.local_mapping(old) {
        return Ok(replacement);
    }
    let new = clone_inst_and_operands_from(source, env, builder, old)?;
    env.register_clone(builder, old, new)?;
    let inst = builder.module().require(new)?;
    // A canonical instruction with children was populated by an earlier builder.
    if new != old
        && !(get_ir_op_info(inst.op()).is_hoistable() && inst.first_decoration_or_child().is_some())
    {
        clone_children_with_scope(source, env, builder, ClonePair { old, new })?;
    }
    Ok(Some(new))
}

pub fn clone_inst(
    env: &mut IrCloneEnv<'_>,
    builder: &mut IrBuilder<'_>,
    old: InstId,
) -> Result<Option<InstId>, IrError> {
    clone_inst_from(None, env, builder, old)
}

pub fn clone_inst_from(
    source: Option<&IrModule>,
    env: &mut IrCloneEnv<'_>,
    builder: &mut IrBuilder<'_>,
    old: InstId,
) -> Result<Option<InstId>, IrError> {
    builder.transact(|builder| clone_inst_impl(source, env, builder, old))
}

pub fn clone_decoration(
    module: &mut IrModule,
    old: InstId,
    new_parent: InstId,
) -> Result<(), IrError> {
    clone_decoration_from(None, None, &mut IrBuilder::new(module), old, new_parent)
}

pub fn clone_decoration_from(
    source: Option<&IrModule>,
    parent_env: Option<&IrCloneEnv<'_>>,
    builder: &mut IrBuilder<'_>,
    old: InstId,
    new_parent: InstId,
) -> Result<(), IrError> {
    let first = builder
        .module()
        .require(new_parent)?
        .first_decoration_or_child();
    let location = first.map_or(InsertLocation::AtEnd(new_parent), InsertLocation::Before);
    let mut env = IrCloneEnv {
        parent: parent_env,
        ..IrCloneEnv::default()
    };
    builder.with_fresh_context(|builder| {
        builder.set_insert_location(location);
        clone_inst_from(source, &mut env, builder, old)?;
        Ok(())
    })
}

/// The value being specialized followed by its arguments in order.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct IrSimpleSpecializationKey {
    pub values: Vec<Option<InstId>>,
}
