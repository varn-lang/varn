use crate::checker::places::Place;
use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{ExprId, TypeNode};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn narrow_is(
        &mut self,
        rec: &mut Recorder,
        expression: ExprId,
        type_ann: TypeNode,
        bind: &BindResult,
        is_true_branch: bool,
        out: &mut Vec<(Place, Type)>,
    ) {
        let Some(place) = self.place_of(rec, expression, bind) else {
            return;
        };
        let view = vn_sem::bind::BindView::new(bind, self.resolver).at(self.cursor.current_scope);
        let target = vn_sem::resolve::resolve_type_node(
            &type_ann,
            Some(&view),
            &mut *std::sync::Arc::make_mut(&mut self.ty_table),
        );
        if is_true_branch {
            out.push((place, target));
            return;
        }
        let held = self.infer_type(rec, expression, bind);
        let narrowed = held.minus(&target, &mut *std::sync::Arc::make_mut(&mut self.ty_table));
        if narrowed != held {
            out.push((place, narrowed));
        }
    }
}
