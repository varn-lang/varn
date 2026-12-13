use super::context::FnEmitter;
use vn_tir::{Resolution, TirExpr, TirExprKind, TirStmt};

impl<'a> FnEmitter<'a> {
    pub(super) fn pin(&mut self, e: TirExpr) -> TirExpr {
        match e.kind {
            TirExprKind::Var => e,
            TirExprKind::IntLit(_)
            | TirExprKind::FloatLit(_)
            | TirExprKind::BoolLit(_)
            | TirExprKind::StrLit(_)
            | TirExprKind::CharLit(_)
            | TirExprKind::NullLit
            | TirExprKind::Binary { .. }
            | TirExprKind::Unary { .. }
            | TirExprKind::Field { .. }
            | TirExprKind::Index { .. }
            | TirExprKind::Call { .. }
            | TirExprKind::MethodCall { .. }
            | TirExprKind::Assign { .. }
            | TirExprKind::ArrayLit(_)
            | TirExprKind::TupleLit(_)
            | TirExprKind::ObjectLit { .. }
            | TirExprKind::Await { .. }
            | TirExprKind::Yield { .. }
            | TirExprKind::Discriminant { .. }
            | TirExprKind::VariantName { .. }
            | TirExprKind::VariantPayload { .. }
            | TirExprKind::TypeTest { .. }
            | TirExprKind::DynamicTypeTest { .. }
            | TirExprKind::ShapeTest { .. }
            | TirExprKind::Cast { .. }
            | TirExprKind::Checked { .. }
            | TirExprKind::Closure { .. }
            | TirExprKind::New { .. }
            | TirExprKind::MakeVariant { .. }
            | TirExprKind::Select { .. }
            | TirExprKind::Seq { .. }
            | TirExprKind::ObjectKeys { .. }
            | TirExprKind::Length { .. }
            | TirExprKind::SuperCall { .. }
            | TirExprKind::SuperMethodCall { .. }
            | TirExprKind::SuperField { .. }
            | TirExprKind::DecimalLit(_)
            | TirExprKind::BigIntLit(_)
            | TirExprKind::RangeLit { .. }
            | TirExprKind::TypeArgs(_)
            | TirExprKind::ObjectRest { .. }
            | TirExprKind::ExtensionCall { .. }
            | TirExprKind::BindExtension { .. } => self.hoist(e),
        }
    }

    pub(super) fn pin_place(&mut self, place: TirExpr) -> TirExpr {
        let TirExpr {
            kind,
            ty,
            res,
            span,
        } = place;
        let kind = match kind {
            TirExprKind::Field { object, name } => TirExprKind::Field {
                object: Box::new(self.pin(*object)),
                name,
            },
            TirExprKind::Index { object, index } => TirExprKind::Index {
                object: Box::new(self.pin(*object)),
                index: Box::new(self.pin(*index)),
            },
            other @ TirExprKind::IntLit(_)
            | other @ TirExprKind::FloatLit(_)
            | other @ TirExprKind::BoolLit(_)
            | other @ TirExprKind::StrLit(_)
            | other @ TirExprKind::CharLit(_)
            | other @ TirExprKind::NullLit
            | other @ TirExprKind::Var
            | other @ TirExprKind::Binary { .. }
            | other @ TirExprKind::Unary { .. }
            | other @ TirExprKind::Call { .. }
            | other @ TirExprKind::MethodCall { .. }
            | other @ TirExprKind::Assign { .. }
            | other @ TirExprKind::ArrayLit(_)
            | other @ TirExprKind::TupleLit(_)
            | other @ TirExprKind::ObjectLit { .. }
            | other @ TirExprKind::Await { .. }
            | other @ TirExprKind::Yield { .. }
            | other @ TirExprKind::Discriminant { .. }
            | other @ TirExprKind::VariantName { .. }
            | other @ TirExprKind::VariantPayload { .. }
            | other @ TirExprKind::TypeTest { .. }
            | other @ TirExprKind::DynamicTypeTest { .. }
            | other @ TirExprKind::ShapeTest { .. }
            | other @ TirExprKind::Cast { .. }
            | other @ TirExprKind::Checked { .. }
            | other @ TirExprKind::Closure { .. }
            | other @ TirExprKind::New { .. }
            | other @ TirExprKind::MakeVariant { .. }
            | other @ TirExprKind::Select { .. }
            | other @ TirExprKind::Seq { .. }
            | other @ TirExprKind::ObjectKeys { .. }
            | other @ TirExprKind::Length { .. }
            | other @ TirExprKind::SuperCall { .. }
            | other @ TirExprKind::SuperMethodCall { .. }
            | other @ TirExprKind::SuperField { .. }
            | other @ TirExprKind::DecimalLit(_)
            | other @ TirExprKind::BigIntLit(_)
            | other @ TirExprKind::RangeLit { .. }
            | other @ TirExprKind::TypeArgs(_)
            | other @ TirExprKind::ObjectRest { .. }
            | other @ TirExprKind::ExtensionCall { .. }
            | other @ TirExprKind::BindExtension { .. } => other,
        };
        TirExpr {
            kind,
            ty,
            res,
            span,
        }
    }

    pub fn hoist(&mut self, e: TirExpr) -> TirExpr {
        let ty = e.ty;
        let span = e.span;
        let local = self.fresh_local(ty);
        self.pending.push(TirStmt::Let {
            local,
            ty,
            init: Some(e),
        });
        TirExpr {
            kind: TirExprKind::Var,
            ty,
            res: Resolution::Local(local),
            span,
        }
    }
}
