use super::context::FnEmitter;
use std::sync::Arc;
use vn_core::ast::ExprId;
use vn_tir::{BackendTy, Resolution, Span, TirExpr, TirExprKind, TirStmt};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_as_cast(
        &mut self,
        expression: ExprId,
        ty: BackendTy,
        bare: bool,
        span: Span,
    ) -> TirExpr {
        let inner = self.lower_expr(expression);
        let inner = if matches!(inner.ty, BackendTy::Nullable(_))
            && !matches!(ty, BackendTy::Nullable(_) | BackendTy::Dynamic(_))
        {
            self.require_present(inner, span)
        } else {
            inner
        };
        if matches!(inner.ty, BackendTy::Enum(..)) && matches!(ty, BackendTy::INT) {
            return self.field_access(
                inner,
                Arc::from(vn_core::MemberKey::RawValue.name()),
                ty,
                span,
            );
        }
        if bare && let Some(named) = self.without_arguments(ty) {
            let checked = self.lower_as_cast_to(inner, named, span);
            return TirExpr {
                kind: TirExprKind::Cast {
                    operand: Box::new(checked),
                },
                ty,
                res: Resolution::None,
                span,
            };
        }
        self.lower_as_cast_to(inner, ty, span)
    }

    fn without_arguments(&self, ty: BackendTy) -> Option<BackendTy> {
        match ty {
            BackendTy::Class(class, args) if args != vn_tir::TyListId::NONE => {
                Some(BackendTy::class(class))
            }
            BackendTy::Enum(id, args) if args != vn_tir::TyListId::NONE => {
                Some(BackendTy::enumeration(id))
            }
            BackendTy::Nullable(_)
            | BackendTy::Class(..)
            | BackendTy::Enum(..)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Str
            | BackendTy::Char
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Unique(..)
            | BackendTy::Literal(_)
            | BackendTy::Array(..)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Tuple(_)
            | BackendTy::Record(_)
            | BackendTy::Fn(_)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Dynamic(_) => None,
        }
    }

    fn lower_as_cast_to(&mut self, inner: TirExpr, ty: BackendTy, _span: Span) -> TirExpr {
        if inner.ty != ty
            && (self.narrows_to_checked_type(inner.ty, ty) || self.checks_structure(inner.ty, ty))
        {
            return self.check_structure(inner, ty);
        }
        self.assert_type(inner, ty)
    }

    fn narrows_to_checked_type(&self, from: BackendTy, to: BackendTy) -> bool {
        let from = from.non_nullable(self.tt);
        let to = to.non_nullable(self.tt);
        match (from, to) {
            (BackendTy::Class(source, _), BackendTy::Class(target, _)) => source != target,
            (
                BackendTy::Dynamic(_),
                BackendTy::Record(_) | BackendTy::Dynamic(vn_tir::DynReason::Interface(_)),
            ) => true,
            _ => false,
        }
    }

    pub(super) fn require_present(&mut self, inner: TirExpr, span: Span) -> TirExpr {
        let ty = inner.ty.non_nullable(self.tt);
        if inner.ty == ty {
            return inner;
        }
        let inner = self.pin(inner);
        self.pending.push(TirStmt::Expr(TirExpr {
            kind: TirExprKind::Unary {
                op: vn_tir::TirUnOp::Present,
                operand: Box::new(inner.clone()),
            },
            ty: inner.ty,
            res: Resolution::None,
            span,
        }));
        TirExpr {
            kind: TirExprKind::Cast {
                operand: Box::new(inner),
            },
            ty,
            res: Resolution::None,
            span,
        }
    }

    fn checks_structure(&self, from: BackendTy, to: BackendTy) -> bool {
        if matches!(to.non_nullable(self.tt), BackendTy::Literal(_)) {
            return true;
        }
        let from = from.non_nullable(self.tt);
        let to = to.non_nullable(self.tt);
        let collection = |t: BackendTy| {
            matches!(
                t,
                BackendTy::Array(..) | BackendTy::Map(..) | BackendTy::Set(_) | BackendTy::Tuple(_)
            )
        };
        let shaped = |t: BackendTy| {
            matches!(
                t,
                BackendTy::Record(_) | BackendTy::Dynamic(vn_tir::DynReason::Interface(_))
            )
        };
        if collection(to) {
            return from != to;
        }
        shaped(to)
            && (collection(from)
                || shaped(from)
                || matches!(from, BackendTy::Dynamic(vn_tir::DynReason::Union(_))))
    }

    fn check_structure(&self, inner: TirExpr, ty: BackendTy) -> TirExpr {
        let span = inner.span;
        TirExpr {
            kind: TirExprKind::Checked {
                operand: Box::new(inner),
                kind: vn_tir::CheckKind::Conform,
            },
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn lower_sequence(&mut self, expressions: &[ExprId], span: Span) -> TirExpr {
        let Some((&last, lead)) = expressions.split_last() else {
            return TirExpr {
                kind: TirExprKind::NullLit,
                ty: BackendTy::Void,
                res: Resolution::None,
                span,
            };
        };
        for &e in lead {
            let te = self.lower_expr(e);
            self.pending.push(TirStmt::Expr(te));
        }
        self.lower_expr(last)
    }

    pub(super) fn lower_conditional(
        &mut self,
        test: ExprId,
        consequent: ExprId,
        alternate: ExprId,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let cond = self.lower_expr(test);
        let cond = self.cast_to(cond, BackendTy::Bool);
        let then_val = self.lower_expr(consequent);
        let else_val = self.lower_expr(alternate);
        let (then_val, else_val) =
            if then_val.ty == else_val.ty || matches!(ty, BackendTy::Dynamic(_)) {
                (then_val, else_val)
            } else {
                (self.cast_to(then_val, ty), self.cast_to(else_val, ty))
            };
        TirExpr {
            kind: TirExprKind::Select {
                cond: Box::new(cond),
                then_val: Box::new(then_val),
                else_val: Box::new(else_val),
            },
            ty,
            res: Resolution::None,
            span,
        }
    }
}
