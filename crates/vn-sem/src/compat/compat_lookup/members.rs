use super::super::arrays;
use super::super::compat_fn_sig::{
    fn_signature_compatible_type, types_compatible_with_fn_signature,
};
use super::super::core::types_compatible_impl;
use super::base::t;
use crate::bind::BindView;
use crate::types::{CheckerTyTable, ClassMemberInfo, ClassMemberKind, ObjectTypeMember, Type};
use rustc_hash::{FxHashMap, FxHashSet};

fn member_fits(
    declared: &ClassMemberInfo,
    given: &Type,
    bind: &BindView,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
) -> bool {
    if declared.ty == *given {
        return true;
    }
    if declared.is_optional
        && let vn_core::TypeKind::Union(list) = table.get(given.0)
    {
        return table.get_list(list).iter().all(|part| {
            let part = t(*part);
            part == Type::Null
                || types_compatible_impl(&declared.ty, &part, Some(bind), cache, in_progress, table)
        });
    }
    declared.is_optional && *given == Type::Null
        || member_value_fits(declared, given, bind, cache, in_progress, table)
}

fn member_value_fits(
    declared: &ClassMemberInfo,
    given: &Type,
    bind: &BindView,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
) -> bool {
    let written = declared.kind == ClassMemberKind::Property && !declared.is_readonly;
    if written {
        arrays::same_element(&declared.ty, given, Some(bind), cache, in_progress, table)
    } else {
        types_compatible_impl(&declared.ty, given, Some(bind), cache, in_progress, table)
    }
}

pub fn class_members_compatible(
    decl_members: &[ClassMemberInfo],
    inf_members: &[ClassMemberInfo],
    bind: &BindView,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
) -> bool {
    for dm in decl_members {
        match dm.kind {
            ClassMemberKind::Property | ClassMemberKind::Getter | ClassMemberKind::Setter => {
                let found = inf_members
                    .iter()
                    .find(|im| im.name == dm.name)
                    .map(|m| (m.ty, m.is_readonly || m.kind == ClassMemberKind::Getter));
                match found {
                    Some((inf_ty, readonly)) => {
                        if readonly && !dm.is_readonly && dm.kind != ClassMemberKind::Getter {
                            return false;
                        }
                        if !member_fits(dm, &inf_ty, bind, cache, in_progress, table) {
                            return false;
                        }
                    }
                    None if !dm.is_optional => return false,
                    None => {}
                }
            }
            ClassMemberKind::Method => {
                if dm.is_optional {
                    continue;
                }
                let Some(inf_m) = inf_members.iter().find(|im| im.name == dm.name) else {
                    return false;
                };
                if inf_m.kind != ClassMemberKind::Method {
                    return false;
                }
                if !types_compatible_impl(&dm.ty, &inf_m.ty, Some(bind), cache, in_progress, table)
                {
                    return false;
                }
            }
            ClassMemberKind::Constructor
            | ClassMemberKind::Function
            | ClassMemberKind::Variable
            | ClassMemberKind::Type(_) => {}
        }
    }
    true
}

pub fn class_members_match_object(
    decl_members: &[ClassMemberInfo],
    inf_fields: &[ObjectTypeMember],
    bind: &BindView,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
) -> bool {
    for dm in decl_members {
        match dm.kind {
            ClassMemberKind::Property | ClassMemberKind::Getter | ClassMemberKind::Setter => {
                let found = inf_fields.iter().find_map(|im| match im {
                    ObjectTypeMember::Property {
                        name, ty, readonly, ..
                    } if name == &dm.name => Some((*ty, *readonly)),
                    ObjectTypeMember::Property { .. }
                    | ObjectTypeMember::Method { .. }
                    | ObjectTypeMember::Callable { .. } => None,
                });
                match found {
                    Some((inf_ty, readonly)) => {
                        if readonly && !dm.is_readonly && dm.kind != ClassMemberKind::Getter {
                            return false;
                        }
                        if !member_fits(dm, &t(inf_ty), bind, cache, in_progress, table) {
                            return false;
                        }
                    }
                    None if !dm.is_optional && !dm.has_init => return false,
                    None => {}
                }
            }
            ClassMemberKind::Method => {
                if dm.is_optional {
                    continue;
                }
                let found = inf_fields.iter().find_map(|im| match im {
                    ObjectTypeMember::Method {
                        name,
                        params,
                        return_type,
                        is_arrow,
                        ..
                    } if name == &dm.name => Some((params.as_slice(), *return_type, *is_arrow)),
                    ObjectTypeMember::Property { .. }
                    | ObjectTypeMember::Method { .. }
                    | ObjectTypeMember::Callable { .. } => None,
                });
                let Some((params, return_type, is_arrow)) = found else {
                    return false;
                };
                if !types_compatible_with_fn_signature(
                    &dm.ty,
                    params,
                    return_type,
                    is_arrow,
                    Some(bind),
                    cache,
                    in_progress,
                    table,
                ) {
                    return false;
                }
            }
            ClassMemberKind::Constructor
            | ClassMemberKind::Function
            | ClassMemberKind::Variable
            | ClassMemberKind::Type(_) => {}
        }
    }
    true
}

pub fn object_matches_class_members(
    decl_fields: &[ObjectTypeMember],
    inf_members: &[ClassMemberInfo],
    bind: &BindView,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
) -> bool {
    for dm in decl_fields {
        match dm {
            ObjectTypeMember::Property {
                name,
                ty,
                optional,
                readonly,
            } => {
                let found = inf_members.iter().find(|im| &im.name == name).map(|m| m.ty);
                match found {
                    Some(inf_ty) => {
                        let fits = if *readonly {
                            types_compatible_impl(
                                &t(*ty),
                                &inf_ty,
                                Some(bind),
                                cache,
                                in_progress,
                                table,
                            )
                        } else {
                            arrays::same_element(
                                &t(*ty),
                                &inf_ty,
                                Some(bind),
                                cache,
                                in_progress,
                                table,
                            )
                        };
                        if !fits {
                            return false;
                        }
                    }
                    None if !*optional => return false,
                    None => {}
                }
            }
            ObjectTypeMember::Method {
                name,
                params,
                return_type,
                optional,
                is_arrow,
                ..
            } => {
                if *optional {
                    continue;
                }
                let Some(inf_m) = inf_members.iter().find(|im| &im.name == name) else {
                    return false;
                };
                if !fn_signature_compatible_type(
                    params,
                    *return_type,
                    *is_arrow,
                    &inf_m.ty,
                    Some(bind),
                    cache,
                    in_progress,
                    table,
                ) {
                    return false;
                }
            }
            ObjectTypeMember::Callable { .. } => {}
        }
    }
    true
}
