use vn_core::ast::ExprKind;

pub fn wraps_after_assign(kind: &ExprKind) -> bool {
    matches!(
        kind,
        ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Pipeline { .. }
            | ExprKind::StrLiteral { .. }
    )
}

pub fn wraps_after_arrow(kind: &ExprKind) -> bool {
    !matches!(
        kind,
        ExprKind::Object { .. }
            | ExprKind::Array { .. }
            | ExprKind::Tuple { .. }
            | ExprKind::Template { .. }
            | ExprKind::TaggedTemplate { .. }
            | ExprKind::Match { .. }
            | ExprKind::ClassExpr { .. }
            | ExprKind::Arrow { .. }
            | ExprKind::Function { .. }
            | ExprKind::Paren { .. }
    )
}
