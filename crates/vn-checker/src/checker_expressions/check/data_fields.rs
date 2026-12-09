use crate::checker::Checker;
use std::sync::Arc;
use vn_core::TypeKind;
use vn_sem::bind::{BindResult, BindView, TypeContext};
use vn_sem::types::{ClassMemberKind, DeclKind, ObjectTypeMember, Type};

impl<'r> Checker<'r> {
    pub(crate) fn data_fields(
        &mut self,
        ty: &Type,
        bind: &BindResult,
    ) -> Option<Vec<(Arc<str>, Type)>> {
        match self.ty_table.get(ty.0) {
            TypeKind::Interface(members) => Some(
                self.ty_table
                    .get_object_members(members)
                    .iter()
                    .filter_map(|member| match member {
                        ObjectTypeMember::Property { name, ty, .. } => {
                            Some((name.clone(), Type::resolved(*ty)))
                        }
                        ObjectTypeMember::Method { .. } | ObjectTypeMember::Callable { .. } => None,
                    })
                    .collect(),
            ),
            TypeKind::Named(..) | TypeKind::Generic(..) => self.nominal_data_fields(ty, bind),
            TypeKind::Record(_)
            | TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => None,
        }
    }

    fn nominal_data_fields(
        &mut self,
        ty: &Type,
        bind: &BindResult,
    ) -> Option<Vec<(Arc<str>, Type)>> {
        let class = self.class_of(ty, bind)?;
        let (name, origin) = class.identity();
        let view = BindView::new(bind, self.resolver);
        let declared = view
            .type_members(DeclKind::Class, name, origin)
            .or_else(|| view.type_members(DeclKind::Interface, name, origin))?;
        let visible: Vec<Arc<str>> = declared
            .iter()
            .filter(|m| {
                !m.is_static
                    && matches!(
                        m.kind,
                        ClassMemberKind::Property | ClassMemberKind::Variable
                    )
                    && self.visibility_refusal(&class, m, bind).is_none()
            })
            .map(|m| m.name.clone())
            .collect();
        Some(
            visible
                .into_iter()
                .filter_map(|field| {
                    let (ty, _) = self.find_member_info(ty, &field, bind)?;
                    Some((field, ty))
                })
                .collect(),
        )
    }
}
