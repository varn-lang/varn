use crate::checker::places::Place;
use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{ExprId, TypeNode};
use vn_core::TypeKind;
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
        let held = self.infer_type(rec, expression, bind);
        let target = self.tested_type(held, target, bind);
        if is_true_branch {
            let proven = self.keeping_unique(held, target);
            out.push((place, proven));
            return;
        }
        let narrowed = held.minus(&target, &mut *std::sync::Arc::make_mut(&mut self.ty_table));
        if narrowed != held {
            out.push((place, narrowed));
        }
    }

    fn keeping_unique(&mut self, held: Type, target: Type) -> Type {
        let members = if let TypeKind::Union(list) = self.ty_table.get(held.0) {
            self.ty_table.get_list(list).to_vec()
        } else {
            vec![held.0]
        };
        let matched: Vec<Type> = members
            .into_iter()
            .map(Type::resolved)
            .filter(|m| *m == target || m.is_unique_over(&target, &self.ty_table))
            .collect();
        if matched.iter().all(|m| *m == target) {
            return target;
        }
        Type::union(matched, std::sync::Arc::make_mut(&mut self.ty_table))
    }
}
