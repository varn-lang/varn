use crate::bind::BindView;
use crate::types::{CheckerTyId, ClassMemberInfo, Type};

#[inline]
pub fn t(id: CheckerTyId) -> Type {
    Type::resolved(id)
}

pub fn is_known_named(bind: &BindView, name: &str) -> bool {
    bind.bind.has_named_type(name)
        || bind
            .bind
            .interner
            .get(name)
            .and_then(|atom| {
                bind.bind
                    .scopes
                    .get(bind.bind.global_scope)
                    .resolve(atom, &bind.bind.scopes)
            })
            .is_some()
}

pub fn named_members(
    bind: &BindView,
    name: &str,
    origin: Option<&str>,
) -> Option<Vec<ClassMemberInfo>> {
    use crate::types::TypeContext;
    bind.type_members(crate::types::DeclKind::Interface, name, origin)
        .or_else(|| bind.type_members(crate::types::DeclKind::Class, name, origin))
        .or_else(|| bind.type_members(crate::types::DeclKind::Namespace, name, origin))
        .or_else(|| bind.type_members(crate::types::DeclKind::Enum, name, origin))
}
