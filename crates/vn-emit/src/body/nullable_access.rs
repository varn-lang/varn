use super::context::FnEmitter;
use vn_tir::{BackendTy, Resolution, Span, TirExpr, TirExprKind};

impl<'a> FnEmitter<'a> {
    pub(super) fn keyed_read_ty(&mut self, container: BackendTy, slot: BackendTy) -> BackendTy {
        match container.non_nullable(self.tt) {
            BackendTy::Map(..) => self.nullable_of(slot),
            BackendTy::Unique(..)
            | BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Array(_)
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
            | BackendTy::Never
            | BackendTy::Dynamic(_) => slot,
        }
    }

    pub(super) fn null_or(&mut self, is_null: TirExpr, value: TirExpr, span: Span) -> TirExpr {
        let result_ty = self.nullable_of(value.ty);
        let value = self.cast_to(value, result_ty);
        self.null_or_typed(is_null, value, result_ty, span)
    }

    pub(super) fn nullable_of(&mut self, ty: BackendTy) -> BackendTy {
        match ty {
            BackendTy::Nullable(_) | BackendTy::Dynamic(_) | BackendTy::Void => ty,
            member @ BackendTy::Unique(..)
            | member @ BackendTy::Literal(_)
            | member @ BackendTy::Num(vn_core::NumKind::Int(_))
            | member @ BackendTy::Num(vn_core::NumKind::Float(_))
            | member @ BackendTy::Bool
            | member @ BackendTy::Char
            | member @ BackendTy::Str
            | member @ BackendTy::Bytes
            | member @ BackendTy::Decimal
            | member @ BackendTy::BigInt
            | member @ BackendTy::Array(_)
            | member @ BackendTy::Map(..)
            | member @ BackendTy::Set(_)
            | member @ BackendTy::Range(_)
            | member @ BackendTy::Task(_)
            | member @ BackendTy::Generator(_)
            | member @ BackendTy::AsyncGenerator(_)
            | member @ BackendTy::ClassObject(_)
            | member @ BackendTy::TaskHandle(_)
            | member @ BackendTy::Tuple(_)
            | member @ BackendTy::Class(..)
            | member @ BackendTy::Record(_)
            | member @ BackendTy::Enum(..)
            | member @ BackendTy::Fn(_)
            | member @ BackendTy::Never => BackendTy::Nullable(self.tt.intern(member)),
        }
    }

    pub(super) fn null_or_typed(
        &mut self,
        is_null: TirExpr,
        value: TirExpr,
        result_ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let null_arm = TirExpr {
            kind: TirExprKind::NullLit,
            ty: result_ty,
            res: Resolution::None,
            span,
        };
        TirExpr {
            kind: TirExprKind::Select {
                cond: Box::new(is_null),
                then_val: Box::new(null_arm),
                else_val: Box::new(value),
            },
            ty: result_ty,
            res: Resolution::None,
            span,
        }
    }
}
