mod access;
mod assigns;
mod calls;
mod casts;
mod closures;
mod compound;
mod control;
mod lits;
mod meta;
mod ops;

use super::context::FnEmitter;
use super::small_utils::span_of;
use vn_core::ast::ExprId;
use vn_tir::{Resolution, TirExpr, TirExprKind};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_expr_node(&mut self, e: ExprId) -> TirExpr {
        let ty = self.expr_ty(e);
        let span = span_of(self.ast_arena, e);
        if let Some(kind) = self.lower_expr_lit(e, ty) {
            return TirExpr {
                kind,
                ty,
                res: Resolution::None,
                span,
            };
        }
        if let Some(node) = self.lower_expr_access(e, ty, span) {
            return node;
        }
        if let Some(node) = self.lower_expr_ops(e, ty, span) {
            return node;
        }
        if let Some(node) = self.lower_expr_meta(e, ty, span) {
            return node;
        }
        if let Some(node) = self.lower_expr_call(e, ty, span) {
            return node;
        }
        if let Some(node) = self.lower_expr_closure(e, ty, span) {
            return node;
        }
        if let Some(node) = self.lower_expr_control(e, ty, span) {
            return node;
        }
        if let Some(node) = self.lower_expr_compound(e, ty, span) {
            return node;
        }
        if let Some(node) = self.lower_expr_cast(e, ty, span) {
            return node;
        }
        if let Some(node) = self.lower_expr_assign(e, ty, span) {
            return node;
        }
        TirExpr {
            kind: TirExprKind::NullLit,
            ty: crate::ty::NULL_TY,
            res: Resolution::None,
            span,
        }
    }
}
