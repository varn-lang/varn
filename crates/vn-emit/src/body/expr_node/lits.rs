use super::super::context::FnEmitter;
use std::sync::Arc;
use vn_core::ast::{ExprId, ExprKind};
use vn_tir::{BackendTy, TirExprKind};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_expr_lit(&mut self, e: ExprId, ty: BackendTy) -> Option<TirExprKind> {
        match &self.ast_arena.expr(e).kind {
            ExprKind::IntLiteral { value, .. } => Some(match ty {
                BackendTy::Num(vn_core::NumKind::Float(kind)) => {
                    TirExprKind::FloatLit(kind.round(*value as f64))
                }
                BackendTy::Decimal => TirExprKind::DecimalLit(Arc::from(value.to_string())),
                BackendTy::BigInt => TirExprKind::BigIntLit(Arc::from(value.to_string())),
                BackendTy::Unique(..)
                | BackendTy::Literal(_)
                | BackendTy::Num(vn_core::NumKind::Int(_))
                | BackendTy::Bool
                | BackendTy::Char
                | BackendTy::Str
                | BackendTy::Bytes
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
                | BackendTy::Class(..)
                | BackendTy::Record(_)
                | BackendTy::Enum(..)
                | BackendTy::Fn(_)
                | BackendTy::Nullable(_)
                | BackendTy::Void
                | BackendTy::Never
                | BackendTy::Dynamic(_) => TirExprKind::IntLit(*value as i64),
            }),
            ExprKind::FloatLiteral { value, .. } => Some(TirExprKind::FloatLit(match ty {
                BackendTy::Num(vn_core::NumKind::Float(kind)) => kind.round(*value),
                BackendTy::Unique(..)
                | BackendTy::Literal(_)
                | BackendTy::Num(vn_core::NumKind::Int(_))
                | BackendTy::Bool
                | BackendTy::Char
                | BackendTy::Str
                | BackendTy::Bytes
                | BackendTy::Decimal
                | BackendTy::BigInt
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
                | BackendTy::Class(..)
                | BackendTy::Record(_)
                | BackendTy::Enum(..)
                | BackendTy::Fn(_)
                | BackendTy::Nullable(_)
                | BackendTy::Void
                | BackendTy::Never
                | BackendTy::Dynamic(_) => *value,
            })),
            ExprKind::BoolLiteral { value } => Some(TirExprKind::BoolLit(*value)),
            ExprKind::StrLiteral { value } => Some(TirExprKind::StrLit(Arc::from(value.as_str()))),
            ExprKind::CharLiteral { value } => Some(TirExprKind::CharLit(*value)),
            ExprKind::NullLiteral => Some(TirExprKind::NullLit),

            ExprKind::DecimalLiteral { raw } => self.lower_decimal_kind(*raw),
            ExprKind::BigIntLiteral { raw } => self.lower_bigint_kind(*raw),

            ExprKind::Template { .. }
            | ExprKind::TaggedTemplate { .. }
            | ExprKind::Identifier { .. }
            | ExprKind::Missing
            | ExprKind::This
            | ExprKind::Super
            | ExprKind::ImportMeta(_)
            | ExprKind::Array { .. }
            | ExprKind::Object { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Update { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Member { .. }
            | ExprKind::Call { .. }
            | ExprKind::New { .. }
            | ExprKind::Function { .. }
            | ExprKind::Arrow { .. }
            | ExprKind::Sequence { .. }
            | ExprKind::Paren { .. }
            | ExprKind::Await { .. }
            | ExprKind::Yield { .. }
            | ExprKind::Spread { .. }
            | ExprKind::Pipeline { .. }
            | ExprKind::Range { .. }
            | ExprKind::NonNull { .. }
            | ExprKind::Try { .. }
            | ExprKind::As { .. }
            | ExprKind::Match { .. }
            | ExprKind::Is { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => None,
        }
    }
}
