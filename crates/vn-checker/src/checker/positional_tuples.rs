use rustc_hash::FxHashSet;
use vn_core::ast::operators::AssignOp;
use vn_core::ast::{ArrayEl, AstArena, Decl, ExprId, ExprKind, Pattern, StmtKind};

pub(super) fn positional_tuples(arena: &AstArena) -> FxHashSet<u32> {
    let mut out = FxHashSet::default();
    for node in arena.exprs() {
        if let ExprKind::Match { subject, .. } = &node.kind {
            mark(arena, *subject, &mut out);
        }
        if let ExprKind::Assign {
            op: AssignOp::Assign,
            target,
            value,
        } = &node.kind
        {
            pair_target(arena, *target, *value, &mut out);
        }
    }
    for node in arena.stmts() {
        if let StmtKind::Decl(decl) = &node.kind
            && let Decl::Variable(variable) = decl.as_ref()
        {
            for declarator in &variable.declarators {
                if declarator.type_ann.is_none()
                    && let Some(init) = declarator.init
                {
                    pair_pattern(arena, &declarator.id, init, &mut out);
                }
            }
        }
    }
    out
}

fn mark(arena: &AstArena, literal: ExprId, out: &mut FxHashSet<u32>) {
    if matches!(arena.expr(literal).kind, ExprKind::Array { .. }) {
        out.insert(literal.index());
    }
}

fn literal_elements(arena: &AstArena, literal: ExprId) -> Option<Vec<ExprId>> {
    let ExprKind::Array { elements } = &arena.expr(literal).kind else {
        return None;
    };
    Some(
        elements
            .iter()
            .map_while(|element| match element {
                ArrayEl::Expr(e) => Some(*e),
                ArrayEl::Spread(_) | ArrayEl::Hole => None,
            })
            .collect(),
    )
}

fn pair_pattern(arena: &AstArena, pattern: &Pattern, value: ExprId, out: &mut FxHashSet<u32>) {
    let Pattern::Array {
        elements,
        rest: None,
        ..
    } = pattern
    else {
        return;
    };
    let Some(values) = literal_elements(arena, value) else {
        return;
    };
    out.insert(value.index());
    for (element, value) in elements.iter().zip(values) {
        let Some(element) = element else { continue };
        let inner = match &element.pattern {
            Pattern::Assignment { left, .. } => left.as_ref(),
            other @ (Pattern::Identifier { .. }
            | Pattern::Array { .. }
            | Pattern::Object { .. }
            | Pattern::Rest { .. }) => other,
        };
        pair_pattern(arena, inner, value, out);
    }
}

fn pair_target(arena: &AstArena, target: ExprId, value: ExprId, out: &mut FxHashSet<u32>) {
    let ExprKind::Array { elements } = &arena.expr(target).kind else {
        return;
    };
    if elements.iter().any(|e| matches!(e, ArrayEl::Spread(_))) {
        return;
    }
    let Some(targets) = literal_elements(arena, target) else {
        return;
    };
    let Some(values) = literal_elements(arena, value) else {
        return;
    };
    out.insert(value.index());
    for (target, value) in targets.into_iter().zip(values) {
        pair_target(arena, target, value, out);
    }
}
