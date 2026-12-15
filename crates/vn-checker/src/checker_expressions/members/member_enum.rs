use std::sync::Arc;

use vn_sem::bind::BindResult;
use vn_sem::types::{FunctionParam, FunctionType, Type};

use crate::checker::Checker;

impl<'r> Checker<'r> {
    pub(crate) fn enum_from_member(&mut self, instance: &Type, bind: &BindResult) -> Option<Type> {
        let vn_core::TypeKind::Named(name_atom, origin_atom) = self.ty_table.get(instance.0) else {
            return None;
        };
        let name = self.resolve_bind_atom(bind, name_atom);
        let origin_modules: Vec<String> = origin_atom
            .map(|o| self.resolve_bind_atom(bind, o).to_string())
            .into_iter()
            .collect();
        if !is_enum_type(self.resolver, bind, &name, &origin_modules) {
            return None;
        }
        let owner = self.resolver.find_bind_for_type(&name, &origin_modules);
        let owner = owner.as_deref().unwrap_or(bind);
        let variants = owner.members_local(vn_sem::types::DeclKind::Enum, name.as_ref())?;
        let has_payload = variants.iter().any(|variant| {
            owner
                .variant_fields(name.as_ref(), &variant.name)
                .is_some_and(|fields| !fields.is_empty())
        });
        if has_payload {
            return None;
        }
        let table = std::sync::Arc::make_mut(&mut self.ty_table);
        let result = Type::make_nullable(*instance, table);
        Some(Type::fn_(
            FunctionType {
                params: vec![FunctionParam {
                    name: Some(std::sync::Arc::from("raw")),
                    ty: Type::Int.0,
                    optional: false,
                    is_rest: false,
                }],
                return_type: result.0,
                is_arrow: false,
                type_params: Vec::new(),
                type_param_defaults: Vec::new(),
                type_param_constraints: Vec::new(),
            },
            table,
        ))
    }
}

pub(crate) fn is_enum_type(
    resolver: &dyn vn_sem::resolver::ImportResolver,
    bind: &BindResult,
    name: &Arc<str>,
    origin_modules: &[String],
) -> bool {
    if bind
        .members_local(vn_sem::types::DeclKind::Enum, name.as_ref())
        .is_some()
    {
        return true;
    }
    if bind
        .core
        .as_ref()
        .is_some_and(|b| b.types.enums.contains_key(name.as_ref()))
    {
        return true;
    }
    if bind.type_members.classes.contains_key(name)
        || bind.type_members.interfaces.contains_key(name)
    {
        return false;
    }
    resolver
        .find_bind_for_type(name, origin_modules)
        .as_ref()
        .is_some_and(|eb| {
            eb.members_local(vn_sem::types::DeclKind::Enum, name.as_ref())
                .is_some()
        })
}
