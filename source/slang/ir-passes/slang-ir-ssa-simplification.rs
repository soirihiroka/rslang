// SPDX-FileCopyrightText: 2016 Carnegie Mellon University and NVIDIA Corporation
// SPDX-FileCopyrightText: 2024 The Khronos Group, Inc.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// Ported from source/slang/ir-passes/slang-ir-ssa-simplification.{h,cpp}
// at 3024065830519bee5e45a13599ee5a6051edd90b.

use crate::{
    compiler_options::{CompilerOptionName, CompilerOptionSet},
    diagnostic_sink::DiagnosticSink,
    ir::{InstId, IrBuilder, IrDiagnosticError, IrError, IrModule},
    ir_dce::{
        IrDeadCodeEliminationOptions, eliminate_dead_code, eliminate_dead_code_from,
        trim_optimizable_types,
    },
    ir_deduplicate_generic_children::deduplicate_generic_children,
    ir_insts_info::IrOp,
    ir_peephole::{
        PeepholeOptimizationOptions, PeepholeTarget, peephole_optimize, peephole_optimize_for_func,
        peephole_optimize_global_scope,
    },
    ir_propagate_func_properties::propagate_func_properties,
    ir_redundancy_removal::{remove_redundancy, remove_redundancy_in_func},
    ir_remove_unused_generic_param::remove_unused_generic_param,
    ir_sccp::{
        apply_sparse_conditional_constant_propagation_for_global_scope,
        apply_sparse_conditional_constant_propagation_for_inst,
    },
    ir_simplify_cfg::{CfgSimplificationOptions, simplify_cfg, simplify_cfg_in_func},
    ir_ssa::construct_ssa_for_inst,
    ir_util::CalleeSideEffectCache,
};

const MAX_ITERATIONS: usize = 8;
const MAX_FUNC_ITERATIONS: usize = 16;

#[derive(Default)]
pub struct IrSimplificationOptions<'a> {
    pub cfg_options: CfgSimplificationOptions,
    pub peephole_options: PeepholeOptimizationOptions,
    pub dead_code_elim_options: IrDeadCodeEliminationOptions<'a>,
    pub minimal_optimization: bool,
    pub remove_redundancy: bool,
    pub hoist_loop_invariant_insts: bool,
}

impl IrSimplificationOptions<'_> {
    pub fn for_target(options: Option<&CompilerOptionSet>) -> Self {
        let mut result = Self::default();
        if let Some(options) = options {
            result.minimal_optimization = options.should_perform_minimum_optimizations();
            if result.minimal_optimization {
                result.cfg_options = CfgSimplificationOptions::fast();
            }
            result.dead_code_elim_options.keep_global_params_alive =
                options.get_bool_option(CompilerOptionName::PreserveParameters);
            result.dead_code_elim_options.use_fast_analysis = result.minimal_optimization;
        }
        result
    }

    pub fn fast(options: Option<&CompilerOptionSet>) -> Self {
        Self {
            cfg_options: CfgSimplificationOptions::fast(),
            ..Self::for_target(options)
        }
    }
}

struct Driver<'a, 's, 'c> {
    options: IrSimplificationOptions<'a>,
    target: Option<PeepholeTarget>,
    sink: Option<&'s mut DiagnosticSink>,
    cache: &'c mut CalleeSideEffectCache,
}

impl Driver<'_, '_, '_> {
    fn has_errors(&self) -> bool {
        self.sink
            .as_ref()
            .is_some_and(|sink| sink.error_count() != 0)
    }

    fn dce(&mut self, module: &mut IrModule, func: Option<InstId>) -> Result<(), IrError> {
        let options = IrDeadCodeEliminationOptions {
            callee_side_effect_cache: Some(&mut *self.cache),
            ..self.options.dead_code_elim_options
        };
        // Temporary evaluated constants can make DCE report changes on
        // every iteration, so DCE never controls the fixed point.
        if let Some(func) = func {
            eliminate_dead_code_from(&mut IrBuilder::new(module), func, options)?;
        } else {
            eliminate_dead_code(module, options)?;
        }
        Ok(())
    }

    fn function_iteration(
        &mut self,
        module: &mut IrModule,
        func: InstId,
        remove: bool,
        ssa: bool,
    ) -> Result<bool, IrDiagnosticError> {
        let mut changed = apply_sparse_conditional_constant_propagation_for_inst(
            module,
            func,
            self.target.map(|t| t.layout),
            self.sink.as_deref_mut(),
            None,
        )?;
        changed |= peephole_optimize_for_func(module, self.target, func)?;
        if remove {
            changed |= remove_redundancy_in_func(
                module,
                func,
                self.options.hoist_loop_invariant_insts,
                Some(&mut *self.cache),
            )?;
        }
        changed |= simplify_cfg_in_func(module, func, self.options.cfg_options)?;
        self.dce(module, Some(func))?;
        if ssa {
            changed |= construct_ssa_for_inst(module, func)?;
        }
        Ok(changed)
    }

    fn globals(&mut self, module: &mut IrModule) -> Result<bool, IrDiagnosticError> {
        apply_sparse_conditional_constant_propagation_for_global_scope(
            module,
            self.target.map(|t| t.layout),
            self.sink.as_deref_mut(),
        )
    }

    fn simplify(&mut self, module: &mut IrModule) -> Result<(), IrDiagnosticError> {
        for _ in 0..MAX_ITERATIONS {
            if self.has_errors() {
                break;
            }
            // Property propagation can change a callee's purity. The inner
            // loop preserves it, so reuse analysis across those iterations.
            self.cache.clear();
            let mut changed = deduplicate_generic_children(module)?;
            changed |= propagate_func_properties(module)?;
            changed |= remove_unused_generic_param(module)?;
            changed |= self.globals(module)?;
            changed |= peephole_optimize_global_scope(module, self.target)?;
            changed |= trim_optimizable_types(module)?;
            let globals = module.children(module.root())?.collect::<Vec<_>>();
            for id in globals {
                if module.inst(id).is_none() {
                    continue;
                }
                let Some(func) = module.match_id_through_attributed_type(Some(id), |op| {
                    op.is_in(
                        IrOp::FirstGlobalValueWithCode,
                        IrOp::LastGlobalValueWithCode,
                    )
                })?
                else {
                    continue;
                };
                for iteration in 0..MAX_FUNC_ITERATIONS {
                    self.dce(module, Some(func))?;
                    let progress = self.function_iteration(
                        module,
                        func,
                        self.options.remove_redundancy,
                        iteration == 0,
                    )?;
                    if !progress {
                        break;
                    }
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        self.dce(module, None)?;
        Ok(())
    }

    fn non_ssa(&mut self, module: &mut IrModule) -> Result<(), IrDiagnosticError> {
        for _ in 0..MAX_ITERATIONS {
            self.cache.clear();
            let mut changed = self.globals(module)?;
            changed |= peephole_optimize(module, self.target, self.options.peephole_options)?;
            if !self.options.minimal_optimization {
                changed |= remove_redundancy(
                    module,
                    self.options.hoist_loop_invariant_insts,
                    Some(&mut *self.cache),
                )?;
            }
            changed |= simplify_cfg(module, self.options.cfg_options)?;
            self.dce(module, None)?;
            if !changed {
                break;
            }
        }
        Ok(())
    }

    fn function(&mut self, module: &mut IrModule, func: InstId) -> Result<(), IrDiagnosticError> {
        for _ in 0..MAX_ITERATIONS {
            if self.has_errors() {
                break;
            }
            self.cache.clear();
            if !self.function_iteration(module, func, !self.options.minimal_optimization, true)? {
                break;
            }
        }
        Ok(())
    }
}

fn run(
    module: &mut IrModule,
    target: Option<PeepholeTarget>,
    mut options: IrSimplificationOptions<'_>,
    sink: Option<&mut DiagnosticSink>,
    apply: impl FnOnce(&mut Driver<'_, '_, '_>, &mut IrModule) -> Result<(), IrDiagnosticError>,
) -> Result<(), IrDiagnosticError> {
    let mut local = CalleeSideEffectCache::new();
    let cache = options
        .dead_code_elim_options
        .callee_side_effect_cache
        .take()
        .unwrap_or(&mut local);
    apply(
        &mut Driver {
            options,
            target,
            sink,
            cache,
        },
        module,
    )
}

pub fn simplify_ir(
    module: &mut IrModule,
    target: Option<PeepholeTarget>,
    options: IrSimplificationOptions<'_>,
    sink: Option<&mut DiagnosticSink>,
) -> Result<(), IrDiagnosticError> {
    let _profile =
        crate::performance_profiler::PerformanceProfilerFuncRAIIContext::new(c"simplifyIR");
    run(module, target, options, sink, |driver, m| {
        driver.simplify(m)
    })
}

pub fn simplify_non_ssa_ir(
    module: &mut IrModule,
    target: Option<PeepholeTarget>,
    options: IrSimplificationOptions<'_>,
    sink: Option<&mut DiagnosticSink>,
) -> Result<(), IrDiagnosticError> {
    run(module, target, options, sink, |driver, m| driver.non_ssa(m))
}

pub fn simplify_func(
    module: &mut IrModule,
    target: Option<PeepholeTarget>,
    func: InstId,
    options: IrSimplificationOptions<'_>,
    sink: Option<&mut DiagnosticSink>,
) -> Result<(), IrDiagnosticError> {
    run(module, target, options, sink, |driver, m| {
        driver.function(m, func)
    })
}
