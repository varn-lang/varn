use super::context::FnEmitter;
use crate::nested_types::TypeSource;
use crate::NameResolver;
use vn_core::ast::{ClassDecl, ExprId};
use vn_tir::{BackendTy, Resolution, Span, TirExpr, TirExprKind};

impl FnEmitter<'_> {
    pub(super) fn lower_class_expression(
        &mut self,
        class: &ClassDecl,
        expr: ExprId,
        span: Span,
    ) -> TirExpr {
        let name = self.m.class_name(class);
        let (Some(slot), Some(id)) = (
            self.m.nested_types.slot(&name),
            self.m.names.class_id(&name),
        ) else {
            unreachable!("every class expression has a type and a slot");
        };
        let build = self.m.nested_types.declare(&name, TypeSource::Expr(expr));
        self.pending.extend(build);
        let instance = self.tt.intern(BackendTy::Class(id));
        TirExpr {
            kind: TirExprKind::Var,
            ty: BackendTy::ClassObject(instance),
            res: Resolution::GlobalSlot(slot),
            span,
        }
    }
}
