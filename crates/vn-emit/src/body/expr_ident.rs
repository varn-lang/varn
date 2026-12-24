use super::context::FnEmitter;
use super::enum_variant::make_variant;
use vn_core::ast::ExprId;
use vn_tir::{BackendTy, Resolution, Span, TirExpr, TirExprKind};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_identifier(
        &mut self,
        e: ExprId,
        name: vn_core::Atom,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let name_str = self.m.interner.resolve(name);
        let res = self.resolve_name(name_str);
        if matches!(res, Resolution::ByName { .. })
            && let Some((enum_id, tag)) = self.bare_variant(e, name_str)
        {
            return make_variant(enum_id, tag, Vec::new(), ty, span);
        }
        let ty = if let Resolution::Local(id) = res
            && matches!(ty, BackendTy::Dynamic(vn_tir::DynReason::Declared))
            && matches!(self.locals[id.0 as usize], BackendTy::Record(_))
        {
            self.locals[id.0 as usize]
        } else if let Resolution::GlobalSlot(slot) = res
            && let Some(&enum_id) = self.m.enum_objects.get(&slot)
        {
            BackendTy::ClassObject(self.tt.intern(BackendTy::enumeration(enum_id)))
        } else {
            ty
        };
        TirExpr {
            kind: TirExprKind::Var,
            ty,
            res,
            span,
        }
    }
}
