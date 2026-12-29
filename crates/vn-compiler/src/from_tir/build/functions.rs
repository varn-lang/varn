use super::context::{Builder, Result};
use crate::from_tir::compile::ModuleScope;
use crate::from_tir::function_values::FunctionValues;
use crate::from_tir::CompileMode;
use crate::ssa::ir::{SsaFunc, SsaVar, Terminator};
use std::sync::Arc;
use vn_tir::DynReason;
use vn_tir::{BackendTy, TirExpr, TirFunction, TirModule, TirStmt};
use vn_types::ssa::SsaOp;

pub(crate) fn defaulted_param_mask(body: &[TirStmt], nparams: usize) -> Vec<bool> {
    let mut mask = vec![false; nparams];
    for stmt in body {
        if let TirStmt::If { cond, .. } = stmt
            && let Some(i) =
                vn_tir::inlinable::absent_param(cond).filter(|i| (*i as usize) < nparams)
        {
            mask[i as usize] = true;
        }
    }
    mask
}

pub(crate) fn build_function(
    scope: &ModuleScope,
    func: &TirFunction,
    self_fn: Option<vn_tir::FnId>,
) -> Result<SsaFunc> {
    build_inner(scope, func, false, &[], self_fn)
}

pub(crate) fn build_top_level(scope: &ModuleScope, export_slots: &[Arc<str>]) -> Result<SsaFunc> {
    build_inner(scope, &scope.tir.top_level, true, export_slots, None)
}

fn build_inner(
    scope: &ModuleScope,
    func: &TirFunction,
    register_module_fns: bool,
    export_slots: &[Arc<str>],
    self_fn: Option<vn_tir::FnId>,
) -> Result<SsaFunc> {
    let ModuleScope {
        tir, lines, mode, ..
    } = *scope;
    let mut pinned = super::super::pinning::captured_vars(func);
    if mode == CompileMode::Debuggable {
        pinned.extend(
            func.bindings
                .iter()
                .filter_map(|binding| super::super::pinning::register_var(binding.slot)),
        );
    }
    let mut b = Builder::with_pinned(tir, pinned, lines);
    b.mode = mode;
    b.function_values = Some(&scope.values);
    b.self_fn = self_fn;
    b.member_of = super::conform::owner_of(tir, |id| {
        tir.function(id).is_some_and(|f| std::ptr::eq(f, func))
    });
    b.next_synthetic = func.locals.len() as u32;
    let entry = b.current;

    let defaulted = defaulted_param_mask(&func.body, func.params.len());
    b.defaulted = func
        .params
        .iter()
        .zip(&defaulted)
        .map(|(pty, defaulted)| defaulted.then_some(*pty))
        .collect();
    for (i, pty) in func.params.iter().enumerate() {
        let t = if defaulted[i] {
            BackendTy::Dynamic(DynReason::Boxed)
        } else {
            *pty
        };
        let v = b.new_value(t);
        b.block_mut(entry).params.push(v);
        b.declared.insert(SsaVar::Param(i as u32), t);
        b.write_var(SsaVar::Param(i as u32), entry, v);
    }

    if register_module_fns {
        b.build_imports();
        for (i, f) in tir.functions.iter().enumerate() {
            if !super::ops::is_free_fn_name(&f.name) {
                continue;
            }
            let fv = b.emit(
                SsaOp::MakeClosure {
                    func: i as u32,
                    upvalues: vec![],
                },
                BackendTy::Dynamic(DynReason::Runtime),
            );
            let store = b.global_store(&f.name, fv);
            b.emit_effect(store);
        }
        b.build_exports(export_slots);
    }

    if func.has_rest
        && let Some((last, pty)) = func.params.iter().enumerate().next_back()
    {
        let rest = b.read_var(SsaVar::Param(last as u32), entry)?;
        b.reify_as(*pty, rest)?;
    }

    b.lower_block(&func.body)?;
    if register_module_fns && b.is_open() {
        b.build_exports(export_slots);
    }
    if b.is_open() {
        b.set_term(Terminator::Return(None));
    }

    Ok(SsaFunc {
        name: func.name.clone(),
        entry,
        blocks: b.blocks,
        values: b.values,
        is_async: func.is_async,
        is_generator: func.is_generator,
        inline_scopes: b.inline_scopes,
        call_shapes: b.call_shapes,
        plain_enums: std::sync::Arc::new(tir.types.plain_enum_ids()),
        rebound_globals: tir.rebound_globals.clone(),
        unit_variants: scope.unit_variants.clone(),
    })
}

pub fn build_module(tir: &TirModule, lines: &[u32]) -> Result<Vec<SsaFunc>> {
    let scope = ModuleScope {
        tir,
        values: FunctionValues::of(tir),
        unit_variants: std::sync::Arc::new(vn_tir::globals::unit_variants(tir)),
        lines,
        mode: CompileMode::Optimized,
    };
    let mut out = Vec::with_capacity(tir.functions.len() + 1);
    out.push(build_function(&scope, &tir.top_level, None)?);
    for (i, f) in tir.functions.iter().enumerate() {
        let id = Some(vn_tir::FnId(i as u32));
        out.push(build_function(&scope, f, id)?);
    }
    Ok(out)
}

impl<'m> Builder<'m> {
    pub(super) fn filled_param_ty(&mut self, cond: &TirExpr) -> Result<Option<BackendTy>> {
        let Some(i) = vn_tir::inlinable::absent_param(cond) else {
            return Ok(None);
        };
        if !self.is_open() || !matches!(self.defaulted.get(i as usize), Some(Some(_))) {
            return Ok(None);
        }
        let filled = self.read_var(SsaVar::Param(i), self.current)?;
        Ok(Some(self.value_ty(filled)))
    }

    pub(super) fn restore_supplied_param(
        &mut self,
        cond: &TirExpr,
        filled: Option<BackendTy>,
    ) -> Result<()> {
        let Some(i) = vn_tir::inlinable::absent_param(cond) else {
            return Ok(());
        };
        let Some(declared) = self.defaulted.get_mut(i as usize).and_then(Option::take) else {
            return Ok(());
        };
        let ty = declared.non_nullable(&self.tir.types).representation();
        if filled != Some(ty) {
            return Ok(());
        }
        let var = SsaVar::Param(i);
        let supplied = self.read_var(var, self.current)?;
        let conv = match ty {
            BackendTy::Num(width) => Some(vn_core::ValueConv::expect_num(width)),
            BackendTy::Bool => Some(vn_core::ValueConv::ExpectBool),
            BackendTy::Str => Some(vn_core::ValueConv::ExpectStr),
            BackendTy::Char => Some(vn_core::ValueConv::ExpectChar),
            BackendTy::Unique(..)
            | BackendTy::Literal(_)
            | BackendTy::Dynamic(_)
            | BackendTy::Nullable(_)
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Void
            | BackendTy::Never => return Ok(()),
            BackendTy::Bytes
            | BackendTy::Enum(..)
            | BackendTy::Record(_)
            | BackendTy::Fn(_)
            | BackendTy::Array(..)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(..) => None,
        };
        let typed = match conv {
            Some(conv) => self.emit(
                SsaOp::Convert {
                    operand: supplied,
                    conv,
                },
                crate::ssa::verify::convert_result_ty(conv),
            ),
            None => self.emit(SsaOp::Cast { operand: supplied }, ty),
        };
        self.write_var(var, self.current, typed);
        Ok(())
    }
}
