use super::context::FnEmitter;
use std::sync::Arc;
use vn_core::ast::ExprId;
use vn_tir::{BackendTy, CheckKind, TirExpr, TirExprKind};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_cond(&mut self, e: ExprId) -> TirExpr {
        let lowered = self.lower_expr(e);
        match lowered.ty {
            BackendTy::Bool | BackendTy::Dynamic(_) => lowered,
            BackendTy::Unique(..)
            | BackendTy::Literal(_)
            | BackendTy::Num(_)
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
            | BackendTy::Tuple(_)
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Enum(..)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never => self.cast_to(lowered, BackendTy::Bool),
        }
    }

    pub(super) fn coerce_to_str(&mut self, e: TirExpr) -> TirExpr {
        if e.ty.representation() == BackendTy::Str {
            return self.cast_to(e, BackendTy::Str);
        }
        if let BackendTy::Class(id, _) = e.ty
            && self.m.classes.get(id.0 as usize).is_some_and(|info| {
                info.method_slot(vn_core::MemberKey::ToString.name())
                    .is_some()
            })
        {
            let span = e.span;
            return self.method_call(
                e,
                Arc::from(vn_core::MemberKey::ToString.name()),
                Vec::new(),
                BackendTy::Str,
                None,
                None,
                span,
            );
        }
        let span = e.span;
        TirExpr {
            kind: TirExprKind::Unary {
                op: vn_tir::TirUnOp::ToStr,
                operand: Box::new(e),
            },
            ty: BackendTy::Str,
            res: vn_tir::Resolution::None,
            span,
        }
    }

    pub(super) fn assert_type(&mut self, e: TirExpr, ty: BackendTy) -> TirExpr {
        let numeric = matches!(ty.non_nullable(self.tt), BackendTy::Num(_));
        if numeric && matches!(ty, BackendTy::Nullable(_)) && matches!(e.ty, BackendTy::Dynamic(_))
        {
            return self.assert_nullable_number(e, ty);
        }
        if !numeric && self.crosses_dynamic_boundary(&e, ty) {
            self.guard_dynamic(e, ty)
        } else {
            self.cast_to(e, ty)
        }
    }

    fn assert_nullable_number(&mut self, e: TirExpr, ty: BackendTy) -> TirExpr {
        let span = e.span;
        let source = self.pin(e);
        let number = self.cast_to(source.clone(), ty.non_nullable(self.tt));
        let absent = TirExpr {
            kind: TirExprKind::Unary {
                op: vn_tir::TirUnOp::IsNull,
                operand: Box::new(source),
            },
            ty: BackendTy::Bool,
            res: vn_tir::Resolution::None,
            span,
        };
        let null = TirExpr {
            kind: TirExprKind::NullLit,
            ty,
            res: vn_tir::Resolution::None,
            span,
        };
        TirExpr {
            kind: TirExprKind::Select {
                cond: Box::new(absent),
                then_val: Box::new(null),
                else_val: Box::new(self.cast_to(number, ty)),
            },
            ty,
            res: vn_tir::Resolution::None,
            span,
        }
    }

    fn crosses_dynamic_boundary(&self, e: &TirExpr, ty: BackendTy) -> bool {
        let BackendTy::Dynamic(reason) = e.ty else {
            return false;
        };
        let untyped = untyped_reason(reason);
        match ty.non_nullable(self.tt) {
            BackendTy::Unique(..)
            | BackendTy::Literal(_)
            | BackendTy::Str
            | BackendTy::Bool
            | BackendTy::Num(_)
            | BackendTy::Class(..) => true,
            BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Enum(..)
            | BackendTy::Fn(_)
            | BackendTy::Char
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Record(_)
            | BackendTy::Dynamic(vn_tir::DynReason::Union(_)) => {
                untyped
                    || matches!(
                        reason,
                        vn_tir::DynReason::Generic
                            | vn_tir::DynReason::Param(_)
                            | vn_tir::DynReason::Interface(_)
                            | vn_tir::DynReason::CoreMember
                            | vn_tir::DynReason::Spread
                    )
            }
            BackendTy::Dynamic(
                vn_tir::DynReason::HostBoundary
                | vn_tir::DynReason::IndexSignature
                | vn_tir::DynReason::Declared
                | vn_tir::DynReason::Opaque
                | vn_tir::DynReason::Interface(_)
                | vn_tir::DynReason::CoreMember
                | vn_tir::DynReason::Spread
                | vn_tir::DynReason::Generic
                | vn_tir::DynReason::Param(_)
                | vn_tir::DynReason::Boxed
                | vn_tir::DynReason::Runtime,
            )
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never => false,
        }
    }

    pub(super) fn guard_dynamic(&mut self, e: TirExpr, ty: BackendTy) -> TirExpr {
        self.guard_with(e, ty, CheckKind::Conform)
    }

    pub(super) fn decode_dynamic(&mut self, e: TirExpr, ty: BackendTy) -> TirExpr {
        self.guard_with(e, ty, CheckKind::Decode)
    }

    fn guard_with(&mut self, e: TirExpr, ty: BackendTy, kind: CheckKind) -> TirExpr {
        let decodes_shape = kind == CheckKind::Decode
            && matches!(
                ty.non_nullable(self.tt),
                BackendTy::Record(_)
                    | BackendTy::Class(..)
                    | BackendTy::Dynamic(vn_tir::DynReason::Interface(_))
            )
            && matches!(e.ty, BackendTy::Dynamic(_));
        if !decodes_shape && !self.crosses_dynamic_boundary(&e, ty) {
            return e;
        }
        let span = e.span;
        TirExpr {
            kind: TirExprKind::Checked {
                operand: Box::new(e),
                kind,
            },
            ty,
            res: vn_tir::Resolution::None,
            span,
        }
    }

    pub(super) fn cast_to(&mut self, e: TirExpr, ty: BackendTy) -> TirExpr {
        if e.ty == ty {
            return e;
        }
        let span = e.span;
        TirExpr {
            kind: TirExprKind::Cast {
                operand: Box::new(e),
            },
            ty,
            res: vn_tir::Resolution::None,
            span,
        }
    }
}

pub(super) fn untyped_reason(reason: vn_tir::DynReason) -> bool {
    match reason {
        vn_tir::DynReason::Declared
        | vn_tir::DynReason::Opaque
        | vn_tir::DynReason::HostBoundary => true,
        vn_tir::DynReason::Union(_)
        | vn_tir::DynReason::IndexSignature
        | vn_tir::DynReason::Interface(_)
        | vn_tir::DynReason::CoreMember
        | vn_tir::DynReason::Spread
        | vn_tir::DynReason::Generic
        | vn_tir::DynReason::Param(_)
        | vn_tir::DynReason::Boxed
        | vn_tir::DynReason::Runtime => false,
    }
}
