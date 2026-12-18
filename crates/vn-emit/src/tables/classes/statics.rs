use super::*;

#[derive(Clone, Copy)]
pub(in super::super) struct StaticMember<'a> {
    pub(in super::super) kind: ClassMemberKind,
    pub(in super::super) name: &'a Arc<str>,
    pub(in super::super) ty: &'a vn_sem::types::Type,
    pub(in super::super) optional: bool,
    pub(in super::super) takes_type_args: bool,
}

impl<'a> From<&'a vn_sem::types::ClassMemberInfo> for StaticMember<'a> {
    fn from(m: &'a vn_sem::types::ClassMemberInfo) -> Self {
        Self {
            kind: m.kind,
            name: &m.name,
            ty: &m.ty,
            optional: m.is_optional,
            takes_type_args: m.takes_type_args,
        }
    }
}

pub(in super::super) fn build_statics<'a>(
    members: impl Iterator<Item = StaticMember<'a>> + Clone,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> Vec<StaticInfo> {
    let members_again = members.clone();
    let mut statics: Vec<StaticInfo> = Vec::new();
    for StaticMember {
        kind,
        name,
        ty,
        optional,
        ..
    } in members.clone()
    {
        match kind {
            ClassMemberKind::Property | ClassMemberKind::Variable => {
                if statics.iter().any(|s| s.name == *name) {
                    continue;
                }
                let static_bt = field_backend_ty(*ty, optional, table, interner, tt, names);
                statics.push(StaticInfo {
                    name: name.clone(),
                    ty: static_bt,
                    sig: None,
                    slot: 0,
                    takes_type_args: false,
                });
            }
            ClassMemberKind::Method
            | ClassMemberKind::Function
            | ClassMemberKind::Constructor
            | ClassMemberKind::Getter
            | ClassMemberKind::Setter
            | ClassMemberKind::Type(_) => {}
        }
    }
    for StaticMember {
        kind,
        name,
        ty,
        takes_type_args,
        ..
    } in members.clone()
    {
        match kind {
            ClassMemberKind::Method | ClassMemberKind::Function => {
                if statics.iter().any(|s| s.name == *name) {
                    continue;
                }
                let sig = intern_signature(ty, table, interner, tt, names);
                statics.push(StaticInfo {
                    name: name.clone(),
                    ty: BackendTy::Fn(sig),
                    sig: Some(sig),
                    slot: 0,
                    takes_type_args,
                });
            }
            ClassMemberKind::Property
            | ClassMemberKind::Variable
            | ClassMemberKind::Constructor
            | ClassMemberKind::Getter
            | ClassMemberKind::Setter
            | ClassMemberKind::Type(_) => {}
        }
    }
    for StaticMember { kind, name, ty, .. } in members_again {
        let accessor = match kind {
            ClassMemberKind::Getter => vn_core::AccessorKind::Get,
            ClassMemberKind::Setter => vn_core::AccessorKind::Set,
            ClassMemberKind::Property
            | ClassMemberKind::Variable
            | ClassMemberKind::Method
            | ClassMemberKind::Function
            | ClassMemberKind::Constructor
            | ClassMemberKind::Type(_) => continue,
        };
        let key: Arc<str> = Arc::from(accessor.key(name));
        if statics.iter().any(|s| s.name == key) {
            continue;
        }
        let sig =
            super::super::signatures::accessor_signature(accessor, ty, table, interner, tt, names);
        statics.push(StaticInfo {
            name: key,
            ty: BackendTy::Fn(sig),
            sig: Some(sig),
            slot: 0,
            takes_type_args: false,
        });
    }
    statics
}

pub(super) fn field_backend_ty(
    ty: vn_sem::types::Type,
    optional: bool,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> BackendTy {
    let inner = lower_type(&ty, table, interner, tt, names);
    if optional && !matches!(inner, BackendTy::Nullable(_)) {
        BackendTy::Nullable(tt.intern(inner))
    } else {
        inner
    }
}
