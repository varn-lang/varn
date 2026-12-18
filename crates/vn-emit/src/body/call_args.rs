use super::context::FnEmitter;
use crate::ty::lower_type;
use std::collections::VecDeque;
use std::sync::Arc;
use vn_core::ast::{Arg, AstId};
use vn_tir::{BackendTy, Resolution, Span, TirArg, TirExpr, TirExprKind};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_arg(&mut self, a: &Arg) -> TirArg {
        match a {
            Arg::Positional(e) => TirArg::Expr(self.lower_expr(*e)),
            Arg::Spread(e) => {
                let source = self.lower_expr(*e);
                let span = super::small_utils::span_of(self.ast_arena, *e);
                TirArg::Spread(self.spread_to_array(*e, source, span))
            }
            Arg::Named { label, value } => TirArg::Named {
                label: Arc::from(label.as_str()),
                value: self.lower_expr(*value),
            },
        }
    }

    pub(super) fn lower_call_args(&mut self, call_id: AstId, args: &[Arg]) -> Vec<TirArg> {
        let lowered = self.lower_args_in_order(call_id, args);
        let Some(checked) = self.m.desugar.call_params.get(&call_id) else {
            return lowered;
        };
        let checked = checked.clone();
        let (names, table, interner) = (self.m.names, self.m.checker_table, self.m.interner);
        let mut spread_seen = false;
        lowered
            .into_iter()
            .enumerate()
            .map(|(i, arg)| match arg {
                TirArg::Expr(e) => match checked_widen_ty(&checked, i, table) {
                    Some(ty) if !spread_seen => {
                        let param = lower_type(&ty, table, interner, self.tt, names);
                        TirArg::Expr(self.widened(e, param))
                    }
                    Some(_) | None => TirArg::Expr(e),
                },
                spread @ TirArg::Spread(_) => {
                    spread_seen = true;
                    spread
                }
                named @ TirArg::Named { .. } => named,
            })
            .collect()
    }

    pub(super) fn checked_signature(
        &mut self,
        call_id: AstId,
        return_ty: BackendTy,
    ) -> Option<vn_tir::SigId> {
        let (params, has_rest) = self.checked_shape(call_id)?;
        Some(self.tt.intern_signature(vn_tir::Signature {
            params,
            return_ty,
            has_rest,
        }))
    }

    pub(super) fn retyped_variant(&self, arg: TirExpr, target: BackendTy) -> TirExpr {
        if let (TirExprKind::MakeVariant { .. }, BackendTy::Enum(wanted, args)) =
            (&arg.kind, target)
            && args != vn_tir::TyListId::NONE
            && matches!(arg.ty, BackendTy::Enum(held, _) if held == wanted)
        {
            return TirExpr { ty: target, ..arg };
        }
        arg
    }

    pub(super) fn widened(&mut self, arg: TirExpr, param: BackendTy) -> TirExpr {
        let target = param.non_nullable(self.tt);
        let arg = self.retyped_variant(arg, target);
        let wider = matches!(
            target,
            BackendTy::FLOAT | BackendTy::Decimal | BackendTy::BigInt
        );
        let remembers_width =
            arg.ty.remembers_its_type() && matches!(target, BackendTy::Dynamic(_));
        if (arg.ty.representation() == BackendTy::INT && wider) || remembers_width {
            self.cast_to(arg, target)
        } else {
            arg
        }
    }

    pub(super) fn checked_shape(
        &mut self,
        call_id: vn_core::ast::AstId,
    ) -> Option<(Vec<BackendTy>, bool)> {
        let checked = self.m.desugar.call_params.get(&call_id)?.clone();
        let (names, table, interner) = (self.m.names, self.m.checker_table, self.m.interner);
        let params = checked
            .iter()
            .map(|param| {
                let lowered = lower_type(&param.ty, table, interner, self.tt, names);
                let boxed = matches!(lowered, BackendTy::Nullable(_) | BackendTy::Dynamic(_));
                if param.optional && !param.is_rest && !boxed {
                    BackendTy::Nullable(self.tt.intern(lowered))
                } else {
                    lowered
                }
            })
            .collect();
        let has_rest = checked.last().is_some_and(|param| param.is_rest);
        Some((params, has_rest))
    }

    fn lower_args_in_order(&mut self, call_id: AstId, args: &[Arg]) -> Vec<TirArg> {
        let mapping = self.m.call_mappings.get(&call_id).cloned();
        let held = holds_args(mapping.as_deref(), args);
        let mut written: Vec<VecDeque<TirArg>> = args
            .iter()
            .map(|a| {
                if held {
                    self.lower_arg_into_locals(a)
                } else {
                    VecDeque::from([self.lower_arg(a)])
                }
            })
            .collect();
        let mut ordered = Vec::with_capacity(args.len());
        if let Some(mapping) = mapping {
            let mut end = mapping.len();
            while end > 0 && mapping[end - 1].is_none() {
                end -= 1;
            }
            for given in &mapping[..end] {
                match given {
                    Some(i) => ordered.extend(written[*i].pop_front()),
                    None => ordered.push(TirArg::Expr(TirExpr {
                        kind: TirExprKind::NullLit,
                        ty: crate::ty::NULL_TY,
                        res: Resolution::None,
                        span: Span::EMPTY,
                    })),
                }
            }
        }
        ordered.extend(written.into_iter().flatten());
        ordered
            .into_iter()
            .map(|arg| match arg {
                TirArg::Named { value, .. } => TirArg::Expr(value),
                positional @ (TirArg::Expr(_) | TirArg::Spread(_)) => positional,
            })
            .collect()
    }

    fn lower_arg_into_locals(&mut self, a: &Arg) -> VecDeque<TirArg> {
        match self.lower_arg(a) {
            TirArg::Expr(value) | TirArg::Named { value, .. } => {
                VecDeque::from([TirArg::Expr(self.hoist(value))])
            }
            TirArg::Spread(value) => {
                let source = self.hoist(value);
                match self.tuple_slots(source.ty) {
                    Some(slots) => slots
                        .into_iter()
                        .enumerate()
                        .map(|(at, ty)| TirArg::Expr(element(&source, at, ty)))
                        .collect(),
                    None => VecDeque::from([TirArg::Spread(source)]),
                }
            }
        }
    }

    fn tuple_slots(&mut self, ty: BackendTy) -> Option<Vec<BackendTy>> {
        match ty {
            BackendTy::Tuple(slots) if self.tt.contains_list(slots) => {
                Some(self.tt.get_list(slots).to_vec())
            }
            BackendTy::Tuple(_)
            | BackendTy::Unique(..)
            | BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Enum(..)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => None,
        }
    }

    pub(super) fn held_before_args(
        &mut self,
        call_id: AstId,
        args: &[Arg],
        target: TirExpr,
    ) -> TirExpr {
        let mapping = self.m.call_mappings.get(&call_id).map(Vec::as_slice);
        if holds_args(mapping, args) {
            self.pin(target)
        } else {
            target
        }
    }

    pub(super) fn sealed_since(&mut self, mark: usize, value: TirExpr) -> TirExpr {
        if self.pending.len() == mark {
            return value;
        }
        let stmts = self.pending.split_off(mark);
        TirExpr {
            ty: value.ty,
            span: value.span,
            res: Resolution::None,
            kind: TirExprKind::Seq {
                stmts,
                value: Box::new(value),
            },
        }
    }
}

fn holds_args(mapping: Option<&[Option<usize>]>, args: &[Arg]) -> bool {
    let reorders = mapping.is_some_and(|mapping| {
        mapping
            .iter()
            .flatten()
            .zip(mapping.iter().flatten().skip(1))
            .any(|(before, after)| before > after)
    });
    reorders || args.iter().any(|a| matches!(a, Arg::Spread(_)))
}

fn element(source: &TirExpr, at: usize, ty: BackendTy) -> TirExpr {
    TirExpr {
        kind: TirExprKind::Index {
            object: Box::new(source.clone()),
            index: Box::new(TirExpr {
                kind: TirExprKind::IntLit(at as i64),
                ty: BackendTy::INT,
                res: Resolution::None,
                span: source.span,
            }),
        },
        ty,
        res: Resolution::None,
        span: source.span,
    }
}

fn checked_widen_ty(
    checked: &[vn_sem::output::CheckedParam],
    at: usize,
    table: &vn_sem::types::CheckerTyTable,
) -> Option<vn_sem::types::Type> {
    let rest_inner = |param: &vn_sem::output::CheckedParam| match table.get(param.ty.0) {
        vn_core::TypeKind::Array(inner) => Some(vn_sem::types::Type::resolved(inner)),
        vn_core::TypeKind::Primitive(_)
        | vn_core::TypeKind::Unique(..)
        | vn_core::TypeKind::Literal(_)
        | vn_core::TypeKind::This
        | vn_core::TypeKind::Union(_)
        | vn_core::TypeKind::Tuple(_)
        | vn_core::TypeKind::Named(..)
        | vn_core::TypeKind::Generic(..)
        | vn_core::TypeKind::Fn(_)
        | vn_core::TypeKind::Record(_)
        | vn_core::TypeKind::Interface(_)
        | vn_core::TypeKind::EnumVariant { .. }
        | vn_core::TypeKind::TypePredicate { .. } => Some(param.ty),
    };
    if let Some(param) = checked.get(at) {
        if param.is_rest {
            return rest_inner(param);
        }
        return Some(param.ty);
    }
    checked
        .last()
        .filter(|param| param.is_rest)
        .and_then(rest_inner)
}
