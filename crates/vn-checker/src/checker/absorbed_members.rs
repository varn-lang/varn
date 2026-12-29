use super::Checker;
use vn_core::TypeKind;
use vn_sem::bind::{BindResult, BindView};
use vn_sem::output::ReducedUnion;
use vn_sem::types::{CheckerTyId, DeclKind, Type, TypeContext};

impl Checker<'_> {
    pub(super) fn collect_reduced_unions(&mut self, bind: &BindResult) -> Vec<ReducedUnion> {
        self.ty_table
            .unions()
            .into_iter()
            .filter_map(|members| {
                let all = self.ty_table.get_list(members).to_vec();
                let kept: Vec<CheckerTyId> = all
                    .iter()
                    .enumerate()
                    .filter(|(at, member)| !self.is_absorbed(bind, &all, *at, **member))
                    .map(|(_, member)| *member)
                    .collect();
                (kept.len() < all.len()).then_some(ReducedUnion { members, kept })
            })
            .collect()
    }

    fn is_absorbed(
        &mut self,
        bind: &BindResult,
        all: &[CheckerTyId],
        at: usize,
        member: CheckerTyId,
    ) -> bool {
        let member = Type::resolved(member);
        self.is_declared_object(bind, &member)
            && all.iter().enumerate().any(|(other_at, other)| {
                let other = Type::resolved(*other);
                other_at != at
                    && self.is_declared_object(bind, &other)
                    && self.types_compatible_cached(&other, &member, Some(bind))
                    && (other_at < at || !self.types_compatible_cached(&member, &other, Some(bind)))
            })
    }

    fn is_declared_object(&self, bind: &BindResult, ty: &Type) -> bool {
        let (TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin)) =
            self.ty_table.get(ty.0)
        else {
            return false;
        };
        let name = self.ty_table.names().resolve(name);
        let origin = origin.and_then(|o| self.ty_table.names().try_resolve(o));
        let view = BindView::new(bind, self.resolver);
        view.class_entry(name, origin).is_some()
            || view
                .type_members(DeclKind::Interface, name, origin)
                .is_some()
    }
}
