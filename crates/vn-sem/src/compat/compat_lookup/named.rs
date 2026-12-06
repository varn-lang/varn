use super::base::named_members;
use super::members::class_members_compatible;
use crate::bind::BindView;
use crate::types::{CheckerTyTable, ClassMemberInfo, Type};
use rustc_hash::{FxHashMap, FxHashSet};

pub fn compatible_named(
    declared: &str,
    origin_decl: Option<&str>,
    inferred: &str,
    origin_inf: Option<&str>,
    bind: Option<&BindView>,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
) -> bool {
    if declared == inferred {
        if origin_decl == origin_inf || origin_decl.is_none() || origin_inf.is_none() {
            return true;
        }
        let origin_decl_str = origin_decl.unwrap_or("");
        let origin_inf_str = origin_inf.unwrap_or("");
        if origin_decl_str == origin_inf_str
            || origin_decl_str.ends_with(origin_inf_str)
            || origin_inf_str.ends_with(origin_decl_str)
        {
            return true;
        }
    }
    let Some(bind) = bind else {
        return true;
    };
    use crate::types::TypeContext;

    if bind
        .type_members(crate::types::DeclKind::Class, declared, origin_decl)
        .is_some()
    {
        if bind
            .type_members(crate::types::DeclKind::Class, inferred, origin_inf)
            .is_none()
        {
            return false;
        }
        let mut current = inferred.to_owned();
        let mut current_origin = origin_inf.map(str::to_owned);
        loop {
            if current == declared {
                return true;
            }
            match bind.class_parent(&current, current_origin.as_deref()) {
                Some(parent) => {
                    current = parent.name.to_string();
                    current_origin = parent.origin.map(|o| o.to_string());
                }
                None => return false,
            }
        }
    }

    if bind
        .type_members(crate::types::DeclKind::Interface, declared, origin_decl)
        .is_some()
        && bind
            .type_members(crate::types::DeclKind::Class, inferred, origin_inf)
            .is_some()
        && !class_declares(bind, inferred, origin_inf, declared)
    {
        return false;
    }

    let decl_members = named_members(bind, declared, origin_decl);
    let inf_members = named_members(bind, inferred, origin_inf);

    let (Some(decl), Some(inf)) = (decl_members, inf_members) else {
        return false;
    };
    let mut scratch = table.clone();
    let instance_members: Vec<ClassMemberInfo> = inf
        .into_iter()
        .filter(|m| !m.is_static)
        .map(|mut m| {
            let promised = decl.iter().find(|d| d.name == m.name);
            if promised.is_some_and(|d| !returns_this(d.ty, &scratch)) {
                m.ty = with_this_as(m.ty, inferred, origin_inf, &mut scratch);
            }
            m
        })
        .collect();
    class_members_compatible(&decl, &instance_members, bind, cache, in_progress, &scratch)
}

fn returns_this(ty: Type, table: &CheckerTyTable) -> bool {
    let vn_core::TypeKind::Fn(id) = table.get(ty.0) else {
        return false;
    };
    matches!(
        table.get(table.get_function(id).return_type),
        vn_core::TypeKind::This
    )
}

fn with_this_as(ty: Type, class: &str, origin: Option<&str>, table: &mut CheckerTyTable) -> Type {
    let vn_core::TypeKind::Fn(id) = table.get(ty.0) else {
        return ty;
    };
    if !returns_this(ty, table) {
        return ty;
    }
    let mut function = table.get_function(id).clone();
    function.return_type =
        Type::named_with_origin(class.to_string(), origin.map(std::sync::Arc::from), table).0;
    let id = table.intern_function(function);
    Type::resolved(table.intern(vn_core::TypeKind::Fn(id)))
}

pub fn class_declares(bind: &BindView, class: &str, origin: Option<&str>, interface: &str) -> bool {
    let mut pending: Vec<(String, Option<String>)> =
        vec![(class.to_owned(), origin.map(str::to_owned))];
    let mut seen: FxHashSet<String> = FxHashSet::default();
    while let Some((name, from)) = pending.pop() {
        if name == interface {
            return true;
        }
        if !seen.insert(name.clone()) {
            continue;
        }
        for parent in bind.heritage(&name, from.as_deref()) {
            pending.push((
                parent.name.to_string(),
                parent.origin.as_deref().map(str::to_owned),
            ));
        }
    }
    false
}

pub fn class_value_satisfies(
    declared: &str,
    origin_decl: Option<&str>,
    declared_args: &[Type],
    instance: &str,
    origin_inst: Option<&str>,
    bind: Option<&BindView>,
    cache: &mut FxHashMap<(Type, Type, usize), bool>,
    in_progress: &mut FxHashSet<(Type, Type, usize)>,
    table: &CheckerTyTable,
) -> bool {
    let Some(bind) = bind else {
        return true;
    };
    use crate::types::TypeContext;
    if bind
        .type_members(crate::types::DeclKind::Interface, declared, origin_decl)
        .is_none()
    {
        return false;
    }
    let (Some(decl), Some(inst)) = (
        named_members(bind, declared, origin_decl),
        named_members(bind, instance, origin_inst),
    ) else {
        return false;
    };
    let own_members = named_members(
        bind,
        vn_core::BuiltinType::Class.name(),
        Some(vn_core::BuiltinType::Class.core_module()),
    )
    .unwrap_or_default();
    let value_members: Vec<ClassMemberInfo> = own_members
        .into_iter()
        .chain(inst.into_iter().filter(|m| m.is_static))
        .collect();
    let mapping: FxHashMap<vn_core::Atom, Type> = bind
        .type_param_names(declared, origin_decl)
        .unwrap_or_default()
        .iter()
        .zip(declared_args)
        .map(|(param, arg)| (vn_core::Atom::of(param), *arg))
        .collect();
    let mut scratch = table.clone();
    let decl: Vec<ClassMemberInfo> = decl
        .into_iter()
        .map(|mut m| {
            m.ty = m.ty.map_generics(&mapping, &mut scratch);
            m
        })
        .collect();
    class_members_compatible(&decl, &value_members, bind, cache, in_progress, &scratch)
}
