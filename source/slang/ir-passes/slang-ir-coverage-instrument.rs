// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-coverage-instrument.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    artifact_associated_impl::{
        ArtifactPostEmitMetadata as Metadata, BindingType, CoverageBranchArmKind,
        CoverageCounterMode, CoverageEntryKind, CoverageTracingEntry, SyntheticResourceAccess,
        SyntheticResourceKnownID, SyntheticResourceRecord, UNBOUNDED_SYNTHETIC_RESOURCE_ARRAY_SIZE,
    },
    diagnostic_sink::DiagnosticSink,
    ir::{
        InsertLocation, InstId, IrBuilder, IrDiagnosticError, IrError, IrModule, LayoutOffset,
        LayoutResourceKind as Kind, LayoutSize, TypeLayoutBuilder, TypeLayoutShape as Shape,
        VarLayoutBuilder,
    },
    ir_insts_info::IrOp,
    ir_layout::{
        LayoutTarget, SizeAndAlignment, cpu_or_cuda, get_natural_offset,
        get_natural_size_and_alignment, is_d3d_target, is_metal_target,
    },
    ir_lower_buffer_element_type::BufferTarget,
    ir_metadata::offset,
    ir_missing_return::{is_khronos_target, is_wgpu_target},
    ir_util::{find_var_layout, is_cpu_target_via_llvm},
    rich_diagnostics::{DiagnosticValue as Value, emit_generated},
    slang_string::SlangString,
    source_loc::{SourceLocType, SourceManager},
};
use std::collections::{HashMap, HashSet};

pub const DEFAULT_COVERAGE_COUNTER_BYTE_WIDTH: i32 = 8;
const NAME: &[u8] = b"__slang_coverage";
const RESOURCE_ID: u32 = SyntheticResourceKnownID::Coverage.0;
const MEMORY_ORDER_RELAXED: i64 = 0;
type R<T> = Result<T, IrError>;

pub struct CoverageOptions<'a> {
    pub enabled: bool,
    pub explicit_binding: i32,
    pub explicit_space: i32,
    pub reserved_spaces: &'a [i32],
    pub counter_byte_width: i32,
    pub boolean_mode: bool,
    pub bindless_index: i32,
}
impl Default for CoverageOptions<'_> {
    fn default() -> Self {
        Self {
            enabled: false,
            explicit_binding: -1,
            explicit_space: -1,
            reserved_spaces: &[],
            counter_byte_width: DEFAULT_COVERAGE_COUNTER_BYTE_WIDTH,
            boolean_mode: false,
            bindless_index: -1,
        }
    }
}
fn resource_kind(format: i32) -> Kind {
    if is_d3d_target(format) {
        Kind::UnorderedAccess
    } else if is_metal_target(format) {
        Kind::MetalBuffer
    } else {
        Kind::DescriptorTableSlot
    }
}
fn as_op(m: &IrModule, id: Option<InstId>, op: IrOp) -> R<Option<InstId>> {
    m.match_id_through_attributed_type(id, |v| v == op)
}
fn arg(m: &IrModule, id: InstId, index: usize) -> R<Option<InstId>> {
    m.require(id)?.checked_operand(index)
}

#[derive(Default, Clone, Copy)]
struct Position {
    space: usize,
    binding: usize,
}
impl Position {
    fn relative(mut self, m: &IrModule, var: InstId, kind: Kind) -> R<(Self, bool)> {
        if let Some((base, _)) = offset(m, var, Kind::RegisterSpace)? {
            self.space = self.space.wrapping_add(base)
        }
        let resource = offset(m, var, kind)?;
        if let Some((binding, space)) = resource {
            self.space = self.space.wrapping_add(space);
            self.binding = self.binding.wrapping_add(binding);
        }
        Ok((self, resource.is_some()))
    }
}

struct Range {
    start: Position,
    count: usize,
    unbounded: bool,
    source: Option<InstId>,
}
impl Range {
    fn contains(&self, space: i32, binding: i32) -> bool {
        let start = self.start.binding as i32;
        space >= 0
            && binding >= 0
            && self.start.space == space as usize
            && binding >= start
            && (self.unbounded || (binding.wrapping_sub(start) as usize) < self.count)
    }
}
struct Bindings<'a> {
    m: &'a IrModule,
    kind: Kind,
    ranges: Vec<Range>,
}
impl<'a> Bindings<'a> {
    fn var(&mut self, var: Option<InstId>, base: Position, source: Option<InstId>) -> R<()> {
        let Some(var) = var else { return Ok(()) };
        let m = self.m;
        let ty = arg(m, var, 0)?;
        let (mut position, bound) = base.relative(m, var, self.kind)?;
        if bound {
            let mut size = LayoutSize::ZERO;
            if let Some(ty) = ty
                && let Some(size_attr) = m.type_layout_find_size_attr(ty, self.kind)?
            {
                size = m.type_size_attr_size(size_attr)?;
            }
            let mut unbounded = size.is_infinite();
            if let Some(source) = source
                && as_op(m, m.data_type(source)?, IrOp::UnsizedArrayType)?.is_some()
            {
                unbounded = true
            }
            self.ranges.push(Range {
                start: position,
                count: size.finite_value().unwrap_or(1).max(1),
                unbounded,
                source,
            })
        }
        if let Some(group) = as_op(m, ty, IrOp::ParameterGroupTypeLayout)? {
            if let Some((space, _)) = offset(m, var, Kind::SubElementRegisterSpace)? {
                position.space = position.space.wrapping_add(space)
            }
            self.var(arg(m, group, 0)?, position, source)?;
            self.var(arg(m, group, 1)?, position, source)?;
        } else {
            self.ty(ty, position, source)?
        }
        Ok(())
    }
    fn ty(&mut self, ty: Option<InstId>, base: Position, source: Option<InstId>) -> R<()> {
        let m = self.m;
        if let Some(record) = as_op(m, ty, IrOp::StructTypeLayout)? {
            for field in m.attribute_run(record, IrOp::StructFieldLayoutAttr)? {
                let key = arg(m, field, 0)?;
                let field_source = if let Some(id) = key
                    && m.require(id)?.source_loc.is_valid()
                {
                    key
                } else {
                    source.or(key)
                };
                self.var(arg(m, field, 1)?, base, field_source)?;
            }
        } else if let Some(array) = as_op(m, ty, IrOp::ArrayTypeLayout)? {
            self.ty(arg(m, array, 0)?, base, source)?;
        }
        Ok(())
    }
    fn params(&mut self, func: InstId, var: Option<InstId>) -> R<()> {
        let Some(var) = var else { return Ok(()) };
        let m = self.m;
        let Some(record) = as_op(m, arg(m, var, 0)?, IrOp::StructTypeLayout)? else {
            return self.var(Some(var), Position::default(), Some(func));
        };
        let (base, _) = Position::default().relative(m, var, self.kind)?;
        let mut params = m.entry_params(func)?;
        for field in m.attribute_run(record, IrOp::StructFieldLayoutAttr)? {
            self.var(arg(m, field, 1)?, base, Some(params.next().unwrap_or(func)))?;
        }
        Ok(())
    }
    fn collect(m: &'a IrModule, scope: Option<InstId>, kind: Kind) -> R<Self> {
        let mut result = Self {
            m,
            kind,
            ranges: Vec::new(),
        };
        result.var(scope, Position::default(), None)?;
        for id in m.children(m.root())? {
            if let Some(param) = as_op(m, Some(id), IrOp::GlobalParam)? {
                result.var(find_var_layout(m, param)?, Position::default(), Some(param))?;
            }
        }
        for id in m.children(m.root())? {
            if let Some(func) = as_op(m, Some(id), IrOp::Func)?
                && let Some(d) = m.find_decoration(func, IrOp::LayoutDecoration)?
                && let Some(entry) = as_op(m, arg(m, d, 0)?, IrOp::EntryPointLayout)?
            {
                result.params(func, arg(m, entry, 0)?)?;
                result.var(arg(m, entry, 1)?, Position::default(), Some(func))?;
            }
        }
        Ok(result)
    }
    fn collision(&self, space: i32, binding: i32) -> R<Option<InstId>> {
        let mut matched = false;
        let mut first = None;
        for range in &self.ranges {
            if range.contains(space, binding) {
                matched = true;
                if let Some(id) = range.source
                    && self.m.require(id)?.source_loc.is_valid()
                {
                    return Ok(Some(id));
                }
                first = first.or(range.source);
            }
        }
        Ok(first.or_else(|| matched.then_some(self.m.root())))
    }
    fn free_binding(&self) -> Option<i32> {
        let mut max = -1;
        for r in &self.ranges {
            if r.start.space != 0 {
                continue;
            }
            if r.unbounded {
                return None;
            }
            max = max.max(i32::try_from(r.start.binding.checked_add(r.count - 1)?).ok()?);
        }
        max.checked_add(1)
    }
    fn allocate(&self, format: i32, reserved: &[i32]) -> Option<(i32, i32)> {
        let khronos = is_khronos_target(format);
        if !(self.kind == Kind::DescriptorTableSlot && khronos)
            && let Some(binding) = self.free_binding()
        {
            return Some((0, binding));
        }
        let mut max = -1;
        for range in &self.ranges {
            max = max.max(i32::try_from(range.start.space).ok()?)
        }
        if khronos {
            max = max.max(reserved.iter().copied().max().unwrap_or(-1))
        }
        Some((max.checked_add(1)?, 0))
    }
}

fn create_buffer(
    b: &mut IrBuilder<'_>,
    format: i32,
    opts: &CoverageOptions<'_>,
    space: i32,
    binding: i32,
) -> R<InstId> {
    b.set_insert_location(InsertLocation::AtEnd(b.module().root()));
    let counter = b.get_type(
        match opts.counter_byte_width {
            4 => IrOp::UIntType,
            8 => IrOp::UInt64Type,
            _ => panic!("coverage counter byte width must be 4 or 8"),
        },
        &[],
    )?;
    let layout = b.get_type(IrOp::DefaultBufferLayoutType, &[])?;
    let buffer = b.get_type(
        IrOp::HLSLRWStructuredBufferType,
        &[Some(counter), Some(layout)],
    )?;
    let ty = if opts.bindless_index >= 0 {
        b.get_array_type_base(IrOp::UnsizedArrayType, buffer, None, None)?
    } else {
        buffer
    };
    let param = b.create_global_param(Some(ty))?;
    b.add_name_hint_decoration(param, NAME)?;
    let kind = resource_kind(format);
    let mut ty = TypeLayoutBuilder::new(Shape::Plain);
    ty.add_resource_usage(kind, LayoutSize::from_raw(1))?;
    if cpu_or_cuda(format) {
        let pointer = size_of::<usize>();
        ty.add_resource_usage(Kind::Uniform, LayoutSize::from_raw(pointer))?;
        ty.add_alignment(Kind::Uniform, pointer as i64)?;
    }
    let mut var = VarLayoutBuilder::new(ty.build(b)?);
    var.find_or_add_resource_info(Kind::RegisterSpace)?.offset =
        LayoutOffset::from_raw(space as usize);
    var.find_or_add_resource_info(kind)?.offset = LayoutOffset::from_raw(binding as usize);
    let layout = var.build(b)?;
    b.add_layout_decoration(param, Some(layout))?;
    Ok(param)
}

fn scope_record(m: &IrModule, scope: InstId) -> R<Option<InstId>> {
    let mut ty = m.var_layout_type(scope)?;
    if let Some(group) = as_op(m, Some(ty), IrOp::ParameterGroupTypeLayout)? {
        ty = m.var_layout_type(m.require(group)?.required_operand(1)?)?;
    }
    as_op(m, Some(ty), IrOp::StructTypeLayout)
}
fn change_type(b: &mut IrBuilder<'_>, old: InstId, ty: InstId) -> R<InstId> {
    let mut new = VarLayoutBuilder::new(ty);
    let m = b.module();
    new.clone_everything_but_offsets_from(m, old)?;
    for attr in m.var_layout_offset_attrs(old)? {
        let info = new.find_or_add_resource_info(m.layout_attr_kind(attr)?)?;
        let (offset, space) = m.var_offset_attr_values(attr)?;
        info.offset = LayoutOffset::from_raw(offset);
        info.space = space;
    }
    new.build(b)
}
fn extend_scope(b: &mut IrBuilder<'_>, old: InstId, buffer: InstId) -> R<InstId> {
    let m = b.module();
    let Some(record) = scope_record(m, old)? else {
        return Ok(old);
    };
    let Some(layout) = find_var_layout(m, buffer)? else {
        return Ok(old);
    };
    let mut fields = Vec::new();
    for field in m.attribute_run(record, IrOp::StructFieldLayoutAttr)? {
        let field = m.require(field)?;
        fields.push((field.required_operand(0)?, field.required_operand(1)?));
    }
    fields.push((buffer, layout));
    let mut ty = TypeLayoutBuilder::new(Shape::Struct(fields));
    ty.add_resource_usage_from(m, record)?;
    let record = ty.build(b)?;
    let m = b.module();
    let outer = if let Some(group) = as_op(
        m,
        Some(m.var_layout_type(old)?),
        IrOp::ParameterGroupTypeLayout,
    )? {
        let container = arg(m, group, 0)?;
        let element = m.require(group)?.required_operand(1)?;
        let new = change_type(b, element, record)?;
        TypeLayoutBuilder::new(Shape::ParameterGroup {
            container,
            element: Some(new),
            offset_element: Some(record),
        })
        .build(b)?
    } else {
        record
    };
    change_type(b, old, outer)
}

fn markers(m: &IrModule) -> R<Vec<InstId>> {
    let mut markers = Vec::new();
    for id in m.children(m.root())? {
        let func = if let Some(generic) = as_op(m, Some(id), IrOp::Generic)? {
            m.innermost_generic_return_value(Some(generic))?
        } else {
            Some(id)
        };
        if let Some(func) = as_op(m, func, IrOp::Func)? {
            for block in m.children(func)? {
                for inst in m.children(block)? {
                    if matches!(
                        m.require(inst)?.op(),
                        IrOp::IncrementCoverageCounter
                            | IrOp::IncrementFunctionCoverageCounter
                            | IrOp::IncrementBranchCoverageCounter
                    ) {
                        markers.push(inst)
                    }
                }
            }
        }
    }
    Ok(markers)
}

// A cycle with an exit is safe to coalesce across. A reachable closed
// component can keep an invocation from ever reaching the next probe.
fn every_path_can_exit(m: &IrModule, func: InstId) -> R<bool> {
    let Some(entry) = m.children(func)?.next() else {
        return Ok(true);
    };
    let mut exits = HashSet::new();
    let mut stack = Vec::new();
    for block in m.children(func)? {
        if let Some(term) = m.block_terminator(block)?
            && matches!(m.require(term)?.op(), IrOp::Return | IrOp::GenericAsm)
        {
            exits.insert(block);
            stack.push(block)
        }
    }
    while let Some(block) = stack.pop() {
        for pred in m.block_predecessors(block)? {
            if let Some(pred) = pred?
                && exits.insert(pred)
            {
                stack.push(pred)
            }
        }
    }
    let mut seen = HashSet::from([entry]);
    stack.push(entry);
    while let Some(block) = stack.pop() {
        if !exits.contains(&block) {
            return Ok(false);
        }
        for succ in m.block_successors(block)?.flatten() {
            if seen.insert(succ) {
                stack.push(succ)
            }
        }
    }
    Ok(true)
}

#[derive(Default)]
struct ExitAnalysis {
    // A call cycle is conservatively considered non-returning while its
    // members are being analyzed.
    may_not_return: HashMap<InstId, bool>,
}
impl ExitAnalysis {
    fn may_not_fall_through(&mut self, m: &IrModule, id: InstId) -> R<bool> {
        match m.require(id)?.op() {
            IrOp::Discard | IrOp::Abort => Ok(true),
            IrOp::Call => {
                let callee = m.get_resolved_inst_for_decorations(arg(m, id, 0)?, false)?;
                let Some(func) = as_op(m, callee, IrOp::Func)? else {
                    return Ok(true);
                };
                if let Some(&result) = self.may_not_return.get(&func) {
                    return Ok(result);
                }
                self.may_not_return.insert(func, true);
                for block in m.children(func)? {
                    for inst in m.children(block)? {
                        if self.may_not_fall_through(m, inst)? {
                            return Ok(true);
                        }
                    }
                }
                let result = !every_path_can_exit(m, func)?;
                self.may_not_return.insert(func, result);
                Ok(result)
            }
            _ => Ok(false),
        }
    }
    fn join(&mut self, m: &IrModule, previous: InstId, next: InstId) -> R<bool> {
        let earlier = m.require(previous)?;
        if earlier.parent() != m.require(next)?.parent() {
            return Ok(false);
        }
        let mut cursor = earlier.next();
        while let Some(id) = cursor {
            if id == next {
                return Ok(true);
            }
            if self.may_not_fall_through(m, id)? {
                return Ok(false);
            }
            cursor = m.require(id)?.next();
        }
        Err(IrError::InvalidInstruction)
    }
}

#[derive(Debug, Default)]
pub struct CoverageCounterSlots {
    pub slots: Vec<usize>,
    pub emits_probe: Vec<bool>,
    pub count: usize,
}
/// Markers in each block must appear contiguously in instruction order.
/// Only the last line marker of a coalesced group emits a runtime probe.
pub fn assign_coverage_counter_slots(m: &IrModule, markers: &[InstId]) -> R<CoverageCounterSlots> {
    let mut analysis = ExitAnalysis::default();
    let mut open: Option<usize> = None;
    let mut slots = CoverageCounterSlots {
        slots: vec![0; markers.len()],
        emits_probe: vec![true; markers.len()],
        count: 0,
    };
    for (i, &id) in markers.iter().enumerate() {
        if m.require(id)?.op() == IrOp::IncrementCoverageCounter
            && let Some(previous) = open.replace(i)
            && analysis.join(m, markers[previous], id)?
        {
            slots.slots[i] = slots.slots[previous];
            slots.emits_probe[previous] = false;
        } else {
            slots.slots[i] = slots.count;
            slots.count += 1;
        }
    }
    Ok(slots)
}

fn entry_for_marker(
    m: &IrModule,
    id: InstId,
    slot: u32,
    boolean: bool,
    sources: Option<&SourceManager>,
    sites: &mut HashMap<(InstId, u32), u32>,
) -> R<CoverageTracingEntry> {
    let inst = m.require(id)?;
    let mut entry = CoverageTracingEntry {
        counter_index: slot,
        counter_mode: if boolean {
            CoverageCounterMode::Boolean
        } else {
            CoverageCounterMode::Count
        },
        ..Default::default()
    };
    if let Some(sources) = sources
        && inst.source_loc.is_valid()
    {
        let loc = sources.humane_loc(inst.source_loc, SourceLocType::Emit);
        if loc.line > 0 {
            entry.file = SlangString::new(&loc.path.found_path);
            entry.line = loc.line as u32;
            entry.start_column = loc.column.max(0) as u32;
        }
    }
    let operand = |index| inst.operands().nth(index).flatten();
    let string = |index| -> R<SlangString> {
        let Some(lit) = as_op(m, operand(index), IrOp::StringLit)? else {
            return Ok(SlangString::default());
        };
        Ok(SlangString::new(m.string_value(lit)?))
    };
    let number = |index| -> R<u32> {
        Ok(m.int_literal_value(operand(index))?
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0))
    };
    match inst.op() {
        IrOp::IncrementFunctionCoverageCounter => {
            entry.kind = CoverageEntryKind::Function;
            entry.function_name = string(0)?;
            entry.function_mangled_name = string(1)?;
        }
        IrOp::IncrementBranchCoverageCounter => {
            entry.kind = CoverageEntryKind::Branch;
            let original = number(0)?;
            assert_ne!(original, 0);
            let parent = m
                .parent_func(id)?
                .expect("coverage branch outside a function");
            let next = sites.len() as u32 + 1;
            entry.branch_site_id = *sites.entry((parent, original)).or_insert(next);
            entry.branch_arm_id = number(1)?;
            entry.branch_arm_kind = match CoverageBranchArmKind(number(2)?) {
                kind @ (CoverageBranchArmKind::TrueArm
                | CoverageBranchArmKind::FalseArm
                | CoverageBranchArmKind::CaseArm
                | CoverageBranchArmKind::DefaultArm) => kind,
                _ => CoverageBranchArmKind::Unknown,
            };
        }
        IrOp::IncrementCoverageCounter => entry.kind = CoverageEntryKind::Line,
        _ => {}
    }
    Ok(entry)
}

fn erase(b: &mut IrBuilder<'_>, markers: &[InstId]) -> R<()> {
    let mut dead = Vec::new();
    for &id in markers {
        b.detach_dead_subtree(id, &mut dead)?
    }
    b.retire_deferred(dead)
}

struct Instrumentation {
    buffer: InstId,
    structured: InstId,
    element: InstId,
    pointer: InstId,
    int: InstId,
}
impl Instrumentation {
    fn new(b: &mut IrBuilder<'_>, buffer: InstId, bindless: bool) -> R<Self> {
        let m = b.module();
        let global = m.data_type(buffer)?.ok_or(IrError::InvalidPayload)?;
        let structured = if bindless {
            m.require(global)?.required_operand(0)?
        } else {
            global
        };
        let element = m.require(structured)?.required_operand(0)?;
        let pointer = b.get_type(IrOp::PtrType, &[Some(element)])?;
        let int = b.get_type(IrOp::IntType, &[])?;
        Ok(Self {
            buffer,
            structured,
            element,
            pointer,
            int,
        })
    }
    fn probe(
        &self,
        b: &mut IrBuilder<'_>,
        id: InstId,
        slot: u32,
        options: &CoverageOptions<'_>,
    ) -> R<()> {
        b.set_insert_location(InsertLocation::Before(id));
        let buffer = if options.bindless_index >= 0 {
            let index = b.get_int_value(self.int, i64::from(options.bindless_index))?;
            b.emit_element_extract_as(Some(self.structured), self.buffer, index)?
        } else {
            self.buffer
        };
        let index = b.get_int_value(self.int, i64::from(slot))?;
        let ptr = b.emit_inst(
            IrOp::RWStructuredBufferGetElementPtr,
            Some(self.pointer),
            &[Some(buffer), Some(index)],
        )?;
        let one = b.get_int_value(self.element, 1)?;
        if options.boolean_mode {
            b.emit_store(ptr, one)?;
        } else {
            let order = b.get_int_value(self.int, MEMORY_ORDER_RELAXED)?;
            b.emit_inst(
                IrOp::AtomicAdd,
                Some(self.element),
                &[ptr, one, order].map(Some),
            )?;
        }
        Ok(())
    }
    fn run(
        &self,
        b: &mut IrBuilder<'_>,
        markers: &[InstId],
        options: &CoverageOptions<'_>,
        sources: Option<&SourceManager>,
        out: &mut Metadata,
    ) -> R<()> {
        let slots = assign_coverage_counter_slots(b.module(), markers)?;
        out.coverage_counter_count =
            u32::try_from(slots.count).expect("coverage counter count exceeds u32");
        out.coverage_counter_byte_width = match b.module().require(self.element)?.op() {
            IrOp::UIntType => 4,
            IrOp::UInt64Type => 8,
            _ => unreachable!("invalid coverage element type"),
        };
        out.coverage_entries.reserve(markers.len());
        let mut sites = HashMap::new();
        for (i, &id) in markers.iter().enumerate() {
            let slot = slots.slots[i] as u32;
            let entry = entry_for_marker(
                b.module(),
                id,
                slot,
                options.boolean_mode,
                sources,
                &mut sites,
            )?;
            out.coverage_entries.push(entry);
            if slots.emits_probe[i] {
                self.probe(b, id, slot, options)?
            }
            debug_assert!(b.module().require(id)?.first_use().is_none());
            erase(b, &[id])?;
        }
        Ok(())
    }
}
fn record(out: &mut Metadata, options: &CoverageOptions<'_>, space: i32, binding: i32) {
    let index = out
        .find_resource_index_by_id(RESOURCE_ID)
        .unwrap_or_else(|| {
            out.synthetic_resources.push(SyntheticResourceRecord {
                id: RESOURCE_ID,
                binding_type: BindingType::MutableRawBuffer,
                access: SyntheticResourceAccess::ReadWrite,
                debug_name: SlangString::new(NAME),
                ..Default::default()
            });
            out.synthetic_resources.len() - 1
        });
    let record = &mut out.synthetic_resources[index];
    record.space = space;
    record.binding = binding;
    record.uniform_offset = -1;
    record.uniform_stride = 0;
    record.bindless_index = options.bindless_index;
    if options.bindless_index >= 0 {
        record.array_size = UNBOUNDED_SYNTHETIC_RESOURCE_ARRAY_SIZE
    }
    debug_assert_eq!(
        options.bindless_index >= 0,
        record.array_size == UNBOUNDED_SYNTHETIC_RESOURCE_ARRAY_SIZE
    );
}

fn stop(
    m: &mut IrModule,
    markers: &[InstId],
    sink: Option<&mut DiagnosticSink>,
    name: &[u8],
    source: Option<InstId>,
) -> Result<(), IrDiagnosticError> {
    if let Some(sink) = sink {
        if let Some(source) = source {
            emit_generated(
                sink,
                name,
                &[("location", Value::Location(m.require(source)?.source_loc))],
            )?;
        } else {
            emit_generated(sink, name, &[])?;
        }
    }
    IrBuilder::new(m).transact(|b| erase(b, markers))?;
    Ok(())
}

pub fn instrument_coverage(
    m: &mut IrModule,
    mut sink: Option<&mut DiagnosticSink>,
    options: &CoverageOptions<'_>,
    target: BufferTarget<'_>,
    scope: &mut Option<InstId>,
    out: &mut Metadata,
) -> Result<(), IrDiagnosticError> {
    let markers = markers(m)?;
    if markers.is_empty() {
        return Ok(());
    }
    if !options.enabled {
        IrBuilder::new(m).transact(|b| erase(b, &markers))?;
        return Ok(());
    }
    let format = target.layout.target;
    if is_wgpu_target(format) || is_cpu_target_via_llvm(format, target.emit_llvm()) {
        return stop(m, &markers, sink, b"coverageTargetNotSupported", None);
    }
    if !options.reserved_spaces.is_empty()
        && !is_khronos_target(format)
        && let Some(sink) = sink.as_deref_mut()
    {
        emit_generated(sink, b"coverageReservedSpaceIgnored", &[])?;
    }
    assert!(options.bindless_index < 0 || is_khronos_target(format));
    let mut user = None;
    for id in m.children(m.root())? {
        if let Some(param) = as_op(m, Some(id), IrOp::GlobalParam)?
            && m.name_hint(param)? == Some(NAME)
        {
            user = Some(param);
            break;
        }
    }
    if user.is_some() {
        return stop(m, &markers, sink, b"coverageBufferReservedName", user);
    }
    let ranges = Bindings::collect(m, *scope, resource_kind(format))?;
    let (space, binding) = if options.explicit_space >= 0 && options.explicit_binding >= 0 {
        let (space, binding) = (options.explicit_space, options.explicit_binding);
        if let Some(id) = ranges.collision(space, binding)? {
            return stop(m, &markers, sink, b"coverageBindingCollision", Some(id));
        }
        (space, binding)
    } else if let Some(pair) = ranges.allocate(format, options.reserved_spaces) {
        pair
    } else {
        return stop(m, &markers, sink, b"coverageBindingExhausted", None);
    };
    let sources = sink.as_deref().and_then(DiagnosticSink::source_manager);
    let mut generated = Metadata::default();
    *scope = IrBuilder::new(m).transact(|b| {
        let buffer = create_buffer(b, format, options, space, binding)?;
        let mut new_scope = *scope;
        if cpu_or_cuda(format)
            && let Some(old) = *scope
        {
            let layout = extend_scope(b, old, buffer)?;
            if layout != old {
                new_scope = Some(layout);
                let root = b.module().root();
                if let Some(decor) = b.module().find_decoration(root, IrOp::LayoutDecoration)? {
                    erase(b, &[decor])?
                }
                b.add_layout_decoration(root, new_scope)?;
            }
        }
        b.with_fresh_context(|b| {
            let inst = Instrumentation::new(b, buffer, options.bindless_index >= 0)?;
            inst.run(b, &markers, options, sources, &mut generated)
        })?;
        Ok(new_scope)
    })?;
    record(
        out,
        options,
        if is_metal_target(format) { -1 } else { space },
        binding,
    );
    out.coverage_counter_count = generated.coverage_counter_count;
    out.coverage_counter_byte_width = generated.coverage_counter_byte_width;
    out.coverage_entries.append(&mut generated.coverage_entries);
    Ok(())
}

fn unique_field(m: &IrModule, scope: InstId) -> R<Option<InstId>> {
    let Some(record) = scope_record(m, scope)? else {
        return Ok(None);
    };
    let mut key = None;
    for field in m.attribute_run(record, IrOp::StructFieldLayoutAttr)? {
        let id = m.require(field)?.required_operand(0)?;
        if m.name_hint(id)? == Some(NAME) && key.replace(id).is_some() {
            return Ok(None);
        }
    }
    let Some(key) = key else { return Ok(None) };
    let mut result = None;
    for id in m.children(m.root())? {
        let Some(param) = as_op(m, Some(id), IrOp::GlobalParam)? else {
            continue;
        };
        let mut ty = m.data_type(param)?;
        if let Some(group) = m.match_id_through_attributed_type(ty, |op| {
            op.is_in(IrOp::FirstParameterGroupType, IrOp::LastParameterGroupType)
        })? {
            ty = arg(m, group, 0)?;
        }
        if let Some(ty) = ty
            && let Some(field) = m.find_struct_field(ty, key)?
        {
            if result.is_some_and(|old| old != field) {
                return Ok(None);
            }
            result = Some(field);
        }
    }
    Ok(result)
}

fn uniform_info(
    m: &mut IrModule,
    scope: Option<InstId>,
    target: LayoutTarget,
) -> R<Option<(i32, i32)>> {
    let Some(scope) = scope else { return Ok(None) };
    let Some(field) = unique_field(m, scope)? else {
        return Ok(None);
    };
    let Ok(offset) = get_natural_offset(m, Some(target), field) else {
        return Ok(None);
    };
    let ty = m.require(field)?.required_operand(1)?;
    let Ok(size) = get_natural_size_and_alignment(m, Some(target), ty) else {
        return Ok(None);
    };
    if size.size == SizeAndAlignment::INDETERMINATE_SIZE {
        return Ok(None);
    }
    Ok(i32::try_from(offset)
        .ok()
        .zip(i32::try_from(size.stride()).ok()))
}

/// Resolve the synthesized field only after CPU or CUDA uniform packing.
pub fn finalize_coverage_instrumentation_metadata(
    m: &mut IrModule,
    sink: Option<&mut DiagnosticSink>,
    enabled: bool,
    scope: Option<InstId>,
    target: Option<LayoutTarget>,
    out: &mut Metadata,
) -> Result<(), IrDiagnosticError> {
    if enabled
        && let Some(index) = out.find_resource_index_by_id(RESOURCE_ID)
        && let Some(target) = target.filter(|t| cpu_or_cuda(t.target))
    {
        if let Some((offset, stride)) = uniform_info(m, scope, target)? {
            let record = &mut out.synthetic_resources[index];
            record.uniform_offset = offset;
            record.uniform_stride = stride;
        } else if let Some(sink) = sink {
            emit_generated(sink, b"coverageUniformLayoutUnavailable", &[])?;
        }
    }
    Ok(())
}
