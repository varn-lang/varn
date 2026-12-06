use crate::checker::places::Place;
use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::BinOp;
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn narrow_null_comparison(
        &mut self,
        rec: &mut Recorder,
        left: ExprId,
        right: ExprId,
        op: BinOp,
        bind: &BindResult,
        is_true_branch: bool,
        out: &mut Vec<(Place, Type)>,
    ) {
        if op != BinOp::Eq && op != BinOp::Ne {
            return;
        }
        let arena = self.ast_arena;
        let subject = if matches!(arena.expr(right).kind, ExprKind::NullLiteral) {
            left
        } else if matches!(arena.expr(left).kind, ExprKind::NullLiteral) {
            right
        } else {
            return;
        };
        if (op == BinOp::Ne) == is_true_branch {
            self.narrow_present(rec, subject, bind, out);
        } else if let Some(place) = self.place_of(rec, subject, bind) {
            let discards = matches!(
                &arena.expr(subject).kind,
                ExprKind::Identifier { name }
                    if bind.interner.resolve(*name) == vn_core::TokenKind::Placeholder.as_str()
                        || bind.interner.resolve(*name) == vn_core::MemberKey::Variant.name()
            );
            if !discards {
                out.push((place, Type::Null));
            }
        }
    }

    fn narrow_present(
        &mut self,
        rec: &mut Recorder,
        subject: ExprId,
        bind: &BindResult,
        out: &mut Vec<(Place, Type)>,
    ) {
        let arena = self.ast_arena;
        if let ExprKind::Member {
            object,
            optional: true,
            ..
        } = &arena.expr(subject).kind
        {
            self.narrow_present(rec, *object, bind, out);
        }
        let Some(place) = self.place_of(rec, subject, bind) else {
            return;
        };
        let held = self.infer_type(rec, subject, bind);
        let present = held.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        if !present.is_unresolved() {
            out.push((place, present));
        }
    }
}
