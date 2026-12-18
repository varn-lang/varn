use super::*;

impl Type {
    pub fn map_generics(
        &self,
        mapping: &FxHashMap<vn_core::Atom, Type>,
        table: &mut CheckerTyTable,
    ) -> Type {
        match table.get(self.0) {
            TypeKind::Named(n, _) => {
                if let Some(t) = mapping.get(&n) {
                    return *t;
                }
                *self
            }
            TypeKind::Generic(n, args, origin) => {
                let arg_ids = table.get_list(args).to_vec();
                let new_args: Vec<CheckerTyId> = arg_ids
                    .into_iter()
                    .map(|a| Type::resolved(a).map_generics(mapping, table).0)
                    .collect();
                let new_list = table.intern_list(&new_args);
                Type(table.intern(TypeKind::Generic(n, new_list, origin)))
            }
            TypeKind::Array(inner) => {
                let mapped = Type::resolved(inner).map_generics(mapping, table);
                Type::array(mapped, table)
            }
            TypeKind::Union(list) => {
                let ids = table.get_list(list).to_vec();
                let new_members: Vec<Type> = ids
                    .into_iter()
                    .map(|id| Type::resolved(id).map_generics(mapping, table))
                    .collect();
                Type::union(new_members, table)
            }
            TypeKind::Fn(fid) => self.map_function(fid, mapping, table, true),
            TypeKind::Record(mid) => {
                let members = table.get_object_members(mid).to_vec();
                let new_members: Vec<ObjectTypeMember> = members
                    .into_iter()
                    .map(|m| m.map_generics(mapping, table))
                    .collect();
                Type::record(new_members, table)
            }
            TypeKind::Interface(mid) => {
                let members = table.get_object_members(mid).to_vec();
                let new_members: Vec<ObjectTypeMember> = members
                    .into_iter()
                    .map(|m| m.map_generics(mapping, table))
                    .collect();
                Type::interface(new_members, table)
            }
            TypeKind::Tuple(els) => {
                let ids = table.get_list(els).to_vec();
                let new_els: Vec<CheckerTyId> = ids
                    .into_iter()
                    .map(|id| Type::resolved(id).map_generics(mapping, table).0)
                    .collect();
                let new_list = table.intern_list(&new_els);
                Type(table.intern(TypeKind::Tuple(new_list)))
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => *self,
        }
    }

    pub fn qualify_nominals(
        self,
        origin: vn_core::Atom,
        is_nominal: &dyn Fn(vn_core::Atom) -> bool,
        table: &mut CheckerTyTable,
    ) -> Self {
        match table.get(self.0) {
            TypeKind::Named(n, None) if is_nominal(n) => {
                Type(table.intern(TypeKind::Named(n, Some(origin))))
            }
            TypeKind::Generic(n, args, current) => {
                let ids = table.get_list(args).to_vec();
                let new_args: Vec<CheckerTyId> = ids
                    .into_iter()
                    .map(|a| {
                        Type::resolved(a)
                            .qualify_nominals(origin, is_nominal, table)
                            .0
                    })
                    .collect();
                let list = table.intern_list(&new_args);
                let origin = current.or_else(|| is_nominal(n).then_some(origin));
                Type(table.intern(TypeKind::Generic(n, list, origin)))
            }
            TypeKind::Array(inner) => {
                let inner = Type::resolved(inner).qualify_nominals(origin, is_nominal, table);
                Type::array(inner, table)
            }
            TypeKind::Union(list) => {
                let ids = table.get_list(list).to_vec();
                let members: Vec<Type> = ids
                    .into_iter()
                    .map(|id| Type::resolved(id).qualify_nominals(origin, is_nominal, table))
                    .collect();
                Type::union(members, table)
            }
            TypeKind::Tuple(els) => {
                let ids = table.get_list(els).to_vec();
                let new_els: Vec<CheckerTyId> = ids
                    .into_iter()
                    .map(|id| {
                        Type::resolved(id)
                            .qualify_nominals(origin, is_nominal, table)
                            .0
                    })
                    .collect();
                let list = table.intern_list(&new_els);
                Type(table.intern(TypeKind::Tuple(list)))
            }
            TypeKind::Fn(fid) => {
                let ft = table.get_function(fid).clone();
                let params = ft
                    .params
                    .iter()
                    .map(|p| FunctionParam {
                        name: p.name.clone(),
                        ty: Type::resolved(p.ty)
                            .qualify_nominals(origin, is_nominal, table)
                            .0,
                        optional: p.optional,
                        is_rest: p.is_rest,
                    })
                    .collect();
                let return_type = Type::resolved(ft.return_type)
                    .qualify_nominals(origin, is_nominal, table)
                    .0;
                Type::fn_(
                    FunctionType {
                        params,
                        return_type,
                        is_arrow: ft.is_arrow,
                        type_params: ft.type_params.clone(),
                        type_param_defaults: ft.type_param_defaults.clone(),
                        type_param_constraints: ft.type_param_constraints.clone(),
                    },
                    table,
                )
            }
            TypeKind::Record(mid) => {
                let members = table.get_object_members(mid).to_vec();
                let members: Vec<ObjectTypeMember> = members
                    .into_iter()
                    .map(|m| {
                        m.map_types(table, &mut |ty, table| {
                            ty.qualify_nominals(origin, is_nominal, table)
                        })
                    })
                    .collect();
                Type::record(members, table)
            }
            TypeKind::Interface(mid) => {
                let members = table.get_object_members(mid).to_vec();
                let members: Vec<ObjectTypeMember> = members
                    .into_iter()
                    .map(|m| {
                        m.map_types(table, &mut |ty, table| {
                            ty.qualify_nominals(origin, is_nominal, table)
                        })
                    })
                    .collect();
                Type::interface(members, table)
            }
            TypeKind::Named(..)
            | TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => self,
        }
    }
}
