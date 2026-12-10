use super::recorder::Recorder;
use super::Checker;
use vn_core::ast::{ExprId, ExprKind, TypeNode};
use vn_core::{Diagnostic, ErrorCode, NumKind};
use vn_sem::bind::BindResult;
use vn_sem::types::numeric_literal::const_int_value;
use vn_sem::types::Type;

impl Checker<'_> {
    pub(crate) fn adopt_wide_literal(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        target: &TypeNode,
        bind: &BindResult,
    ) {
        let wide = const_int_value(self.ast_arena, expr)
            .is_some_and(|value| value > i128::from(vn_core::INT_MAX));
        if wide {
            let target = self.resolve_type_node_cached(target, bind);
            self.record_literal_adoption(rec, &target, expr);
        }
    }

    pub(super) fn check_wide_literals(&mut self, rec: &Recorder) {
        for (node, id) in self.ast_arena.exprs().zip(0u32..) {
            let ExprKind::IntLiteral { value, .. } = &node.kind else {
                continue;
            };
            if *value <= i128::from(vn_core::INT_MAX) {
                continue;
            }
            let held = rec.adopted_literals.get(&id).copied();
            let holds = held.is_some_and(|ty| {
                ty.num_kind() == Some(NumKind::U64) || ty == Type::Decimal || ty == Type::BigInt
            });
            if holds {
                continue;
            }
            self.diagnostics.push(
                Diagnostic::error(
                    ErrorCode::IntegerOverflow,
                    format!(
                        "integer literal `{value}` does not fit int: only a `u64`, a `bigint` or a `decimal` holds it"
                    ),
                )
                .with_file(self.source_file.clone())
                .with_range(node.range),
            );
        }
    }
}
