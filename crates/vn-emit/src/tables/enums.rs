use super::signatures::accessor_signature;
use super::{intern_signature, NameIndex};
use crate::ty::lower_type;
use crate::ty::NameResolver;
use std::sync::Arc;
use vn_core::AtomInterner;
use vn_sem::bind::BindResult;
use vn_sem::types::{CheckerTyTable, ClassMemberKind};
use vn_tir::{EnumInfo, TyTable, VariantInfo, VtableEntry};

pub(super) fn build_enums(
    bind: &BindResult,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &NameIndex,
    enum_names: &[Arc<str>],
) -> Vec<EnumInfo> {
    enum_names
        .iter()
        .map(|name| {
            tt.open_params(
                vn_tir::ParamOwner::Type(name.clone()),
                names.declared_params(name),
            );
            let info = EnumInfo {
                name: name.clone(),
                origin: None,
                fields: enum_fields(
                    bind.type_members
                        .enums
                        .get(name)
                        .into_iter()
                        .flatten()
                        .map(|m| {
                            (
                                m.kind,
                                &m.name,
                                &m.ty,
                                m.offset,
                                m.is_static,
                                m.is_abstract,
                                m.takes_type_args,
                            )
                        }),
                    table,
                    interner,
                    tt,
                    names,
                ),
                members: enum_members(
                    bind.type_members
                        .enums
                        .get(name)
                        .into_iter()
                        .flatten()
                        .map(|m| {
                            (
                                m.kind,
                                &m.name,
                                &m.ty,
                                m.offset,
                                m.is_static,
                                m.is_abstract,
                                m.takes_type_args,
                            )
                        }),
                    table,
                    interner,
                    tt,
                    names,
                ),
                statics: {
                    let variant_names: Vec<Arc<str>> = bind
                        .enum_layout(name)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|variant| variant.name)
                        .collect();
                    let statics = super::classes::build_statics(
                        bind.type_members
                            .enums
                            .get(name)
                            .into_iter()
                            .flatten()
                            .filter(|m| {
                                m.is_static
                                    && m.name.as_ref() != vn_core::TokenKind::Constructor.as_str()
                            })
                            .map(super::classes::StaticMember::from),
                        table,
                        interner,
                        tt,
                        names,
                    );
                    variants_first(statics, &variant_names)
                },
                variants: bind
                    .enum_layout(name)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|variant| VariantInfo {
                        name: variant.name,
                        tag: variant.tag,
                        payload: variant
                            .fields
                            .iter()
                            .map(|(_, ty)| lower_type(ty, table, interner, tt, names))
                            .collect(),
                        field_names: variant
                            .fields
                            .iter()
                            .map(|(field, _)| field.clone())
                            .collect(),
                    })
                    .collect(),
                plain: false,
                implements: Vec::new(),
                type_variance: Vec::new(),
            };
            tt.close_params();
            info
        })
        .collect()
}

pub(super) fn local_enum_is_plain(bind: &BindResult, name: &Arc<str>) -> bool {
    let has_data_field = bind
        .type_members
        .enums
        .get(name)
        .into_iter()
        .flatten()
        .any(|m| !m.is_static && !m.is_abstract && is_data_member(m.kind));
    !has_data_field
        && bind
            .enum_layout(name)
            .unwrap_or_default()
            .iter()
            .all(|variant| variant.fields.is_empty() && i32::try_from(variant.tag).is_ok())
}

pub(super) fn foreign_enum_is_plain(f: &vn_sem::output::ForeignEnum) -> bool {
    !f.members
        .iter()
        .any(|m| !m.is_static && !m.is_abstract && is_data_member(m.kind))
        && f.variants
            .iter()
            .all(|variant| variant.fields.is_empty() && i32::try_from(variant.tag).is_ok())
}

fn is_data_member(kind: ClassMemberKind) -> bool {
    match kind {
        ClassMemberKind::Property | ClassMemberKind::Variable => true,
        ClassMemberKind::Method
        | ClassMemberKind::Function
        | ClassMemberKind::Constructor
        | ClassMemberKind::Getter
        | ClassMemberKind::Setter
        | ClassMemberKind::Type(_) => false,
    }
}

pub(super) fn enum_fields<'a>(
    members: impl Iterator<
        Item = (
            ClassMemberKind,
            &'a Arc<str>,
            &'a vn_sem::types::Type,
            u32,
            bool,
            bool,
            bool,
        ),
    >,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> Vec<vn_tir::FieldInfo> {
    let mut ordered: Vec<_> = members
        .filter(|(kind, _, _, _, is_static, is_abstract, _)| {
            !is_static
                && !is_abstract
                && match kind {
                    ClassMemberKind::Property | ClassMemberKind::Variable => true,
                    ClassMemberKind::Method
                    | ClassMemberKind::Function
                    | ClassMemberKind::Constructor
                    | ClassMemberKind::Getter
                    | ClassMemberKind::Setter
                    | ClassMemberKind::Type(_) => false,
                }
        })
        .collect();
    ordered.sort_by_key(|m| m.3);
    ordered
        .into_iter()
        .enumerate()
        .map(|(slot, (_, name, ty, _, _, _, _))| vn_tir::FieldInfo {
            name: name.clone(),
            ty: lower_type(ty, table, interner, tt, names),
            slot: slot as u16,
        })
        .collect()
}

pub(super) fn variants_first(
    mut statics: Vec<vn_tir::StaticInfo>,
    variant_names: &[Arc<str>],
) -> Vec<vn_tir::StaticInfo> {
    statics.sort_by_key(|s| {
        variant_names
            .iter()
            .position(|name| *name == s.name)
            .unwrap_or(variant_names.len())
    });
    statics
}

pub(super) fn enum_members<'a>(
    members: impl Iterator<
        Item = (
            ClassMemberKind,
            &'a Arc<str>,
            &'a vn_sem::types::Type,
            u32,
            bool,
            bool,
            bool,
        ),
    >,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> Vec<VtableEntry> {
    use vn_core::AccessorKind;
    let mut ordered: Vec<_> = members.collect();
    ordered.sort_by_key(|m| m.3);
    let mut out: Vec<VtableEntry> = Vec::new();
    let push =
        |key: Arc<str>, sig: vn_tir::SigId, takes_type_args: bool, out: &mut Vec<VtableEntry>| {
            if let Some(entry) = out.iter_mut().find(|e| e.name == key) {
                entry.sig = sig;
                entry.takes_type_args = takes_type_args;
            } else {
                out.push(VtableEntry {
                    name: key,
                    sig,
                    takes_type_args,
                });
            }
        };
    for (kind, name, ty, _, is_static, is_abstract, takes_type_args) in ordered.iter().copied() {
        if is_static || is_abstract {
            continue;
        }
        match kind {
            ClassMemberKind::Method | ClassMemberKind::Function | ClassMemberKind::Constructor => {
                push(
                    name.clone(),
                    intern_signature(ty, table, interner, tt, names),
                    takes_type_args,
                    &mut out,
                );
            }
            ClassMemberKind::Property
            | ClassMemberKind::Variable
            | ClassMemberKind::Getter
            | ClassMemberKind::Setter
            | ClassMemberKind::Type(_) => {}
        }
    }
    for (kind, name, ty, _, is_static, is_abstract, _) in ordered.iter().copied() {
        if is_static || is_abstract {
            continue;
        }
        match kind {
            ClassMemberKind::Getter => {
                push(
                    Arc::from(AccessorKind::Get.key(name)),
                    accessor_signature(AccessorKind::Get, ty, table, interner, tt, names),
                    false,
                    &mut out,
                );
            }
            ClassMemberKind::Setter => {
                push(
                    Arc::from(AccessorKind::Set.key(name)),
                    accessor_signature(AccessorKind::Set, ty, table, interner, tt, names),
                    false,
                    &mut out,
                );
            }
            ClassMemberKind::Method
            | ClassMemberKind::Function
            | ClassMemberKind::Constructor
            | ClassMemberKind::Property
            | ClassMemberKind::Variable
            | ClassMemberKind::Type(_) => {}
        }
    }
    out
}
