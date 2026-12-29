use std::sync::Arc;

use crate::checker::Checker;
use vn_core::TypeKind;
use vn_sem::bind::BindResult;
use vn_sem::types::{ObjectTypeMember, Type};

impl<'r> Checker<'r> {
    pub(crate) fn collect_member_names(&self, ty: &Type, bind: &BindResult) -> Vec<Arc<str>> {
        let resolved = self.member_input(*ty, bind);
        let ty = &resolved;
        let ty_kind = self.ty_table.get(ty.0);
        match ty_kind {
            TypeKind::Record(mid) | TypeKind::Interface(mid) => self
                .ty_table
                .get_object_members(mid)
                .iter()
                .filter_map(|m| match m {
                    ObjectTypeMember::Property { name, .. }
                    | ObjectTypeMember::Method { name, .. } => Some(name.clone()),
                    ObjectTypeMember::Callable { .. } => None,
                })
                .collect(),
            TypeKind::Named(cn, origin) | TypeKind::Generic(cn, _, origin) => {
                let cn_str = super::member_atom::resolve_atom_text(bind, cn);
                let foreign = origin
                    .map(|module| super::member_atom::resolve_atom_text(bind, module).to_string())
                    .filter(|module| **module != *bind.source_file)
                    .and_then(|module| self.resolver.find_bind_for_type(&cn_str, &[module]));
                foreign
                    .as_deref()
                    .unwrap_or(bind)
                    .get_class_entry(&cn_str)
                    .map(|entry| entry.members.iter().map(|m| m.name.clone()).collect())
                    .unwrap_or_default()
            }
            TypeKind::Union(list) => {
                let mut names: Vec<Arc<str>> = Vec::new();
                for id in self.ty_table.get_list(list).to_vec() {
                    let m = Type::resolved(id);
                    if !m.is_nullable(&self.ty_table) {
                        names.extend(self.collect_member_names(&m, bind));
                    }
                }
                names.sort_unstable();
                names.dedup();
                names
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => Vec::new(),
        }
    }
}
