use super::signatures::{accessor_signature, intern_signature};
use super::NameIndex;
use crate::ty::{lower_type, NameResolver};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use vn_core::AtomInterner;
use vn_sem::bind::BindResult;
use vn_sem::types::{CheckerTyTable, ClassMemberKind};
use vn_tir::{Ancestry, BackendTy, ClassInfo, Signature, StaticInfo, TyTable, VtableEntry};

type ForeignFields = std::collections::BTreeMap<Arc<str>, Vec<vn_sem::output::InheritedField>>;
pub(super) fn build_classes(
    bind: &BindResult,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &NameIndex,
    class_names: &[Arc<str>],
    foreign: &ForeignFields,
    foreign_parent_infos: &[ClassInfo],
) -> Vec<ClassInfo> {
    let mut built: Vec<Option<ClassInfo>> = vec![None; class_names.len()];
    for i in 0..class_names.len() {
        build_with_parents(
            bind,
            table,
            interner,
            tt,
            names,
            class_names,
            foreign,
            foreign_parent_infos,
            i,
            &mut built,
        );
    }
    built
        .into_iter()
        .map(|c| c.expect("every class is built"))
        .collect()
}
fn build_with_parents(
    bind: &BindResult,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &NameIndex,
    class_names: &[Arc<str>],
    foreign: &ForeignFields,
    foreign_parent_infos: &[ClassInfo],
    i: usize,
    built: &mut [Option<ClassInfo>],
) {
    let mut chain = vec![i];
    let mut cur = i;
    while let Some(p) = bind
        .class_parents
        .get(&class_names[cur])
        .and_then(|p| names.parent_class_id(p))
        .map(|id| id.0 as usize)
    {
        if p >= class_names.len() || built[p].is_some() || chain.contains(&p) {
            break;
        }
        chain.push(p);
        cur = p;
    }
    for &c in chain.iter().rev() {
        if built[c].is_none() {
            tt.open_params(
                vn_tir::ParamOwner::Type(class_names[c].clone()),
                names.declared_params(&class_names[c]),
            );
            let info = build_one_class(
                bind,
                table,
                interner,
                tt,
                names,
                class_names,
                &class_names[c],
                foreign.get(&class_names[c]).map(Vec::as_slice),
                foreign_parent_infos,
                built,
            );
            tt.close_params();
            built[c] = Some(info);
        }
    }
}
fn build_one_class(
    bind: &BindResult,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &NameIndex,
    class_names: &[Arc<str>],
    name: &Arc<str>,
    foreign: Option<&[vn_sem::output::InheritedField]>,
    foreign_parent_infos: &[ClassInfo],
    built: &[Option<ClassInfo>],
) -> ClassInfo {
    let parent_name = bind.class_parents.get(name);
    let parent_id = parent_name.and_then(|p| names.parent_class_id(p));
    let parent_info = parent_id.and_then(|id| {
        let idx = id.0 as usize;
        if idx < class_names.len() {
            built.get(idx)?.as_ref()
        } else {
            names.foreign_parent_info(id, class_names.len(), foreign_parent_infos)
        }
    });
    let mut inherited_fields: FxHashMap<Arc<str>, ()> = parent_info
        .map(|p| p.fields.iter().map(|f| (f.name.clone(), ())).collect())
        .unwrap_or_default();

    let foreign_prefix: Vec<(Arc<str>, BackendTy)> = foreign
        .filter(|_| parent_name.is_some() && parent_id.is_none())
        .unwrap_or_default()
        .iter()
        .map(|f| {
            inherited_fields.insert(f.name.clone(), ());
            let ty = field_backend_ty(f.ty, f.optional, table, interner, tt, names);
            (f.name.clone(), ty)
        })
        .collect();

    let mut fields: Vec<(Arc<str>, BackendTy)> = Vec::new();
    let members = bind
        .type_members
        .classes
        .get(name)
        .map(|e| e.members.as_slice())
        .unwrap_or(&[]);

    let statics = build_statics(
        members
            .iter()
            .filter(|m| m.is_static)
            .map(StaticMember::from),
        table,
        interner,
        tt,
        names,
    );

    let mut seen_field: FxHashMap<Arc<str>, ()> = FxHashMap::default();
    let mut method_names: Vec<Arc<str>> = Vec::new();
    let mut method_sig: FxHashMap<Arc<str>, vn_tir::SigId> = FxHashMap::default();
    let typed: FxHashSet<Arc<str>> = members
        .iter()
        .filter(|m| !m.is_static && m.takes_type_args)
        .map(|m| m.name.clone())
        .collect();

    let mut constructor = None;
    let mut push_method = |key: Arc<str>, sig: vn_tir::SigId, order: &mut Vec<Arc<str>>| {
        if method_sig.insert(key.clone(), sig).is_none() {
            order.push(key);
        }
    };

    let mut ordered: Vec<_> = members.iter().collect();
    ordered.sort_by_key(|m| m.offset);

    for m in &ordered {
        if m.is_static {
            continue;
        }
        match m.kind {
            ClassMemberKind::Property | ClassMemberKind::Variable => {
                if !m.is_abstract
                    && !inherited_fields.contains_key(&m.name)
                    && seen_field.insert(m.name.clone(), ()).is_none()
                {
                    let field_bt =
                        field_backend_ty(m.ty, m.is_optional, table, interner, tt, names);
                    fields.push((m.name.clone(), field_bt));
                }
            }
            ClassMemberKind::Method | ClassMemberKind::Function => {
                let generics = if let vn_core::TypeKind::Fn(function) = table.get(m.ty.0) {
                    table.get_function(function).type_params.clone()
                } else {
                    Vec::new()
                };
                tt.open_params(
                    vn_tir::ParamOwner::Member {
                        of: name.clone(),
                        name: m.name.clone(),
                    },
                    generics,
                );
                let mut sig = intern_signature(&m.ty, table, interner, tt, names);
                tt.close_params();
                if let vn_core::TypeKind::Fn(function) = table.get(m.ty.0)
                    && table.get_function(function).return_type == vn_sem::types::Type::This.0
                    && let Some(class) = names.class_id(name)
                    && let Some(mut receiver_bound) = tt.signature(sig).cloned()
                {
                    receiver_bound.return_ty = BackendTy::Class(class);
                    sig = tt.intern_signature(receiver_bound);
                }
                push_method(m.name.clone(), sig, &mut method_names);
            }
            ClassMemberKind::Constructor => {
                let sig = intern_signature(&m.ty, table, interner, tt, names);
                constructor = Some(sig);
                push_method(
                    Arc::from(vn_core::TokenKind::Constructor.as_str()),
                    sig,
                    &mut method_names,
                );
            }
            ClassMemberKind::Getter | ClassMemberKind::Setter | ClassMemberKind::Type(_) => {}
        }
    }

    if !method_names
        .iter()
        .any(|n| n.as_ref() == vn_core::TokenKind::Constructor.as_str())
    {
        let mut parent_ctor = None;
        if let Some(p) = parent_info
            && p.method_slot(vn_core::TokenKind::Constructor.as_str())
                .is_some()
        {
            parent_ctor = p.constructor;
        }
        let has_init = ordered
            .iter()
            .any(|m| !m.is_static && m.kind == ClassMemberKind::Property && m.has_init);
        if let Some(psig) = parent_ctor {
            constructor = Some(psig);
        } else if has_init {
            let id = tt.intern_signature(Signature {
                params: Vec::new(),
                return_ty: BackendTy::Void,
                has_rest: false,
            });
            constructor = Some(id);
            push_method(
                Arc::from(vn_core::TokenKind::Constructor.as_str()),
                id,
                &mut method_names,
            );
        }
    }

    for m in &ordered {
        if m.is_static {
            continue;
        }
        match m.kind {
            ClassMemberKind::Getter => {
                let sig = accessor_signature(
                    vn_core::AccessorKind::Get,
                    &m.ty,
                    table,
                    interner,
                    tt,
                    names,
                );
                push_method(
                    Arc::from(vn_core::AccessorKind::Get.key(&m.name)),
                    sig,
                    &mut method_names,
                );
            }
            ClassMemberKind::Setter => {
                let sig = accessor_signature(
                    vn_core::AccessorKind::Set,
                    &m.ty,
                    table,
                    interner,
                    tt,
                    names,
                );
                push_method(
                    Arc::from(vn_core::AccessorKind::Set.key(&m.name)),
                    sig,
                    &mut method_names,
                );
            }
            ClassMemberKind::Property
            | ClassMemberKind::Variable
            | ClassMemberKind::Method
            | ClassMemberKind::Function
            | ClassMemberKind::Constructor
            | ClassMemberKind::Type(_) => {}
        }
    }

    let methods: Vec<VtableEntry> = method_names
        .into_iter()
        .map(|name| VtableEntry {
            sig: method_sig[&name],
            takes_type_args: typed.contains(&name),
            name,
        })
        .collect();

    let ancestry = match parent_id.zip(parent_info) {
        Some((id, info)) => Ancestry::Local(id, info),
        None if !foreign_prefix.is_empty() => Ancestry::Foreign(foreign_prefix),
        None => Ancestry::Root,
    };
    let mut info =
        ClassInfo::new_with_methods(name.clone(), ancestry, fields, methods, statics, tt);
    let hidden: Vec<Arc<str>> = members
        .iter()
        .filter(|m| {
            !m.is_static
                && matches!(
                    m.kind,
                    ClassMemberKind::Property | ClassMemberKind::Variable
                )
                && m.visibility
                    .is_some_and(|v| v != vn_core::ast::operators::Visibility::Public)
        })
        .map(|m| m.name.clone())
        .collect();
    info.hide_fields(&hidden);
    info.parent_args = parent_name
        .map(|parent| parent.args.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|arg| crate::ty::lower_type(arg, table, interner, tt, names))
        .collect();
    info.constructor = constructor;
    info.layout.is_value = bind
        .get_class_entry(name)
        .is_some_and(|entry| entry.is_struct);
    info
}

#[derive(Clone, Copy)]
pub(super) struct StaticMember<'a> {
    pub(super) kind: ClassMemberKind,
    pub(super) name: &'a Arc<str>,
    pub(super) ty: &'a vn_sem::types::Type,
    pub(super) optional: bool,
    pub(super) takes_type_args: bool,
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

pub(super) fn build_statics<'a>(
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
        let sig = super::signatures::accessor_signature(accessor, ty, table, interner, tt, names);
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

fn field_backend_ty(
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

pub(crate) fn inherited_constructor(
    classes: &[ClassInfo],
    class: vn_tir::ClassId,
) -> Option<vn_tir::SigId> {
    let mut current = Some(class);
    for _ in 0..=classes.len() {
        let info = classes.get(current?.0 as usize)?;
        if let Some(sig) = info.constructor {
            return Some(sig);
        }
        current = info.parent;
    }
    None
}
