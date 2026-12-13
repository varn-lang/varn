use crate::children::child_exprs;
use crate::{Resolution, TirExpr, TirExprKind, TirStmt, TirUpvalue};

pub fn stays_bound(rest: &[TirStmt], local: u32) -> bool {
    rest.iter().all(|stmt| stmt_keeps(stmt, local))
}

fn stmt_keeps(stmt: &TirStmt, local: u32) -> bool {
    match stmt {
        TirStmt::Expr(e) | TirStmt::Throw(e) => expr_keeps(e, local),
        TirStmt::Let { init, .. } => init.iter().all(|e| expr_keeps(e, local)),
        TirStmt::Return(value) => value.iter().all(|e| expr_keeps(e, local)),
        TirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            expr_keeps(cond, local)
                && stays_bound(then_body, local)
                && stays_bound(else_body, local)
        }
        TirStmt::Loop { cond, body } => expr_keeps(cond, local) && stays_bound(body, local),
        TirStmt::Try {
            body, catch_body, ..
        } => stays_bound(body, local) && stays_bound(catch_body, local),
        TirStmt::Break | TirStmt::Continue | TirStmt::NoMatch(_) | TirStmt::BuildClass(_) => true,
    }
}

fn expr_keeps(e: &TirExpr, local: u32) -> bool {
    let own = match &e.kind {
        TirExprKind::Assign { target, .. } => !names_local(target, local),
        TirExprKind::Closure { upvalues, .. } => !upvalues
            .iter()
            .any(|u| matches!(u, TirUpvalue::ParentLocal(id) if *id == local)),
        TirExprKind::Seq { stmts, .. } => stays_bound(stmts, local),
        TirExprKind::IntLit(_)
        | TirExprKind::FloatLit(_)
        | TirExprKind::BoolLit(_)
        | TirExprKind::StrLit(_)
        | TirExprKind::CharLit(_)
        | TirExprKind::NullLit
        | TirExprKind::TypeArgs(_)
        | TirExprKind::Var
        | TirExprKind::Binary { .. }
        | TirExprKind::Unary { .. }
        | TirExprKind::Field { .. }
        | TirExprKind::Index { .. }
        | TirExprKind::Call { .. }
        | TirExprKind::MethodCall { .. }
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
        | TirExprKind::New { .. }
        | TirExprKind::MakeVariant { .. }
        | TirExprKind::Select { .. }
        | TirExprKind::RangeLit { .. }
        | TirExprKind::ObjectRest { .. }
        | TirExprKind::ExtensionCall { .. }
        | TirExprKind::BindExtension { .. }
        | TirExprKind::ObjectKeys { .. }
        | TirExprKind::Length { .. }
        | TirExprKind::DecimalLit(_)
        | TirExprKind::BigIntLit(_)
        | TirExprKind::SuperCall { .. }
        | TirExprKind::SuperMethodCall { .. }
        | TirExprKind::SuperField { .. } => true,
    };
    own && child_exprs(e).into_iter().all(|c| expr_keeps(c, local))
}

fn names_local(target: &TirExpr, local: u32) -> bool {
    matches!(target.kind, TirExprKind::Var)
        && matches!(&target.res, Resolution::Local(id) if id.0 == local)
}
