use crate::bind::BindView;
use crate::types::{CheckerTyTable, ClassMemberInfo, ClassMemberKind, DeclKind, Type, TypeContext};
use std::sync::Arc;
use vn_core::TypeKind;

pub(super) enum NominalShape<'a> {
    Aggregate {
        member_types: Vec<Type>,
        params: Vec<Arc<str>>,
        view: &'a BindView<'a>,
        table: &'a CheckerTyTable,
    },
    ReferenceClass,
    Interface,
    Unknown,
}

pub(super) fn with_nominal<R>(
    name: &str,
    origin: Option<&str>,
    bind: &BindView,
    table: &CheckerTyTable,
    visit: impl FnOnce(NominalShape<'_>) -> R,
) -> R {
    let owner = bind.foreign(origin);
    let owner_view = owner
        .as_ref()
        .map(|owning_bind| BindView::new(owning_bind, bind.resolver));
    let view = owner_view.as_ref().unwrap_or(bind);
    let member_table: &CheckerTyTable = owner
        .as_ref()
        .map_or(table, |owning_bind| &*owning_bind.ty_table);

    if let Some(variants) = view.type_members(DeclKind::Enum, name, origin) {
        let member_types = variants
            .iter()
            .filter(|variant| variant.kind == ClassMemberKind::Property)
            .flat_map(|variant| variant_payload_types(variant, member_table))
            .collect();
        return visit(NominalShape::Aggregate {
            member_types,
            params: view.type_param_names(name, origin).unwrap_or_default(),
            view,
            table: member_table,
        });
    }
    if let Some(members) = view.type_members(DeclKind::Class, name, origin) {
        let is_struct = view
            .class_entry(name, origin)
            .is_some_and(|entry| entry.is_struct);
        if !is_struct {
            return visit(NominalShape::ReferenceClass);
        }
        let member_types = members
            .iter()
            .filter(|member| !member.is_static && member.kind == ClassMemberKind::Property)
            .map(|member| member.ty)
            .collect();
        return visit(NominalShape::Aggregate {
            member_types,
            params: view.type_param_names(name, origin).unwrap_or_default(),
            view,
            table: member_table,
        });
    }
    if view
        .type_members(DeclKind::Interface, name, origin)
        .is_some()
    {
        return visit(NominalShape::Interface);
    }
    visit(NominalShape::Unknown)
}

pub(super) fn names_a_parameter(
    member_ty: &Type,
    params: &[Arc<str>],
    view: &BindView,
    table: &CheckerTyTable,
) -> bool {
    let TypeKind::Named(member_name, None) = table.get(member_ty.0) else {
        return false;
    };
    super::resolve::resolve_atom(Some(view), member_name)
        .is_some_and(|text| params.iter().any(|param| &**param == text.as_str()))
}

pub(super) fn variant_payload_types(
    variant: &ClassMemberInfo,
    table: &CheckerTyTable,
) -> Vec<Type> {
    let TypeKind::Fn(constructor) = table.get(variant.ty.0) else {
        return Vec::new();
    };
    table
        .get_function(constructor)
        .params
        .iter()
        .map(|param| Type::resolved(param.ty))
        .collect()
}
