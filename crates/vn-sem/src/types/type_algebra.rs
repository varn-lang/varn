use super::*;
mod qualify;

impl Type {
    pub fn is_bytes(&self, table: &CheckerTyTable) -> bool {
        self.is_builtin(vn_core::BuiltinType::Bytes, table)
    }

    pub fn is_nullable(&self, table: &CheckerTyTable) -> bool {
        match table.get(self.0) {
            TypeKind::Primitive(vn_core::LangPrimitive::Null) => true,
            TypeKind::Union(list) => table
                .get_list(list)
                .iter()
                .any(|m| Type::resolved(*m).is_nullable(table)),
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Tuple(_)
            | TypeKind::Named(..)
            | TypeKind::Generic(..)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => false,
        }
    }

    pub fn make_nullable(ty: Type, table: &mut CheckerTyTable) -> Type {
        if ty.is_nullable(table) {
            ty
        } else {
            Type::union(vec![ty, Type::Null], table)
        }
    }

    pub fn non_nullified(&self, table: &mut CheckerTyTable) -> Type {
        match table.get(self.0) {
            TypeKind::Primitive(vn_core::LangPrimitive::Null) => Type::Never,
            TypeKind::Union(list) => {
                let members: Vec<Type> = table
                    .get_list(list)
                    .iter()
                    .map(|id| Type::resolved(*id))
                    .collect();
                let new_members: Vec<Type> = members
                    .into_iter()
                    .filter(|m| !m.is_nullable(table))
                    .collect();

                if new_members.is_empty() {
                    Type::Never
                } else if new_members.len() == 1 {
                    new_members.into_iter().next().unwrap_or(Type::Never)
                } else {
                    let ids: Vec<CheckerTyId> = new_members.iter().map(|m| m.0).collect();
                    let new_list = table.intern_list(&ids);
                    Type::resolved(table.intern(TypeKind::Union(new_list)))
                }
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Tuple(_)
            | TypeKind::Named(..)
            | TypeKind::Generic(..)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => *self,
        }
    }

    pub fn is_unique_over(&self, base: &Type, table: &CheckerTyTable) -> bool {
        matches!(
            (table.get(self.0), table.get(base.0)),
            (TypeKind::Unique(_, _, held), TypeKind::Primitive(tested)) if held == tested
        )
    }

    pub fn minus(&self, other: &Type, table: &mut CheckerTyTable) -> Type {
        if self == other || self.is_unique_over(other, table) {
            return Type::Never;
        }
        match table.get(self.0) {
            TypeKind::Union(list) => {
                let members: Vec<CheckerTyId> = table.get_list(list).to_vec();
                let dynamic_array = {
                    let arr = Type::array(Type::Unknown, table);
                    arr.0
                };
                let mut kept: Vec<CheckerTyId> = Vec::with_capacity(members.len());
                for id in members {
                    if id == other.0 || Type::resolved(id).is_unique_over(other, table) {
                        continue;
                    }
                    if let (TypeKind::Array(_), TypeKind::Array(_)) =
                        (table.get(id), table.get(other.0))
                        && (other.0 == dynamic_array || id == other.0)
                    {
                        continue;
                    }
                    kept.push(id);
                }
                if kept.is_empty() {
                    Type::Never
                } else if kept.len() == 1 {
                    Type::resolved(kept[0])
                } else {
                    let new_list = table.intern_list(&kept);
                    Type::resolved(table.intern(TypeKind::Union(new_list)))
                }
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Tuple(_)
            | TypeKind::Named(..)
            | TypeKind::Generic(..)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => *self,
        }
    }

    pub fn instantiate_signature(
        &self,
        mapping: &FxHashMap<vn_core::Atom, Type>,
        table: &mut CheckerTyTable,
    ) -> Type {
        if let TypeKind::Fn(fid) = table.get(self.0) {
            return self.map_function(fid, mapping, table, false);
        }
        self.map_generics(mapping, table)
    }

    fn map_function(
        &self,
        fid: FunctionTypeId,
        mapping: &FxHashMap<vn_core::Atom, Type>,
        table: &mut CheckerTyTable,
        own_parameters_shadow: bool,
    ) -> Type {
        let ft = table.get_function(fid).clone();
        let shadowed: FxHashMap<vn_core::Atom, Type>;
        let mapping = if own_parameters_shadow
            && ft
                .type_params
                .iter()
                .any(|name| mapping.contains_key(&vn_core::Atom::of(name)))
        {
            shadowed = mapping
                .iter()
                .filter(|(name, _)| {
                    !ft.type_params
                        .iter()
                        .any(|own| vn_core::Atom::of(own) == **name)
                })
                .map(|(name, ty)| (*name, *ty))
                .collect();
            &shadowed
        } else {
            mapping
        };
        let mut new_params: Vec<FunctionParam> = Vec::with_capacity(ft.params.len());
        for p in &ft.params {
            if p.is_rest
                && let Some(slots) = rest_pack_slots(p.ty, mapping, table)
            {
                for (at, slot) in slots.into_iter().enumerate() {
                    new_params.push(FunctionParam {
                        name: Some(std::sync::Arc::from(format!("arg{at}"))),
                        ty: slot,
                        optional: false,
                        is_rest: false,
                    });
                }
                continue;
            }
            new_params.push(FunctionParam {
                name: p.name.clone(),
                ty: Type::resolved(p.ty).map_generics(mapping, table).0,
                optional: p.optional,
                is_rest: p.is_rest,
            });
        }
        let new_ret = Type::resolved(ft.return_type)
            .map_generics(mapping, table)
            .0;
        Type::fn_(
            FunctionType {
                params: new_params,
                return_type: new_ret,
                is_arrow: ft.is_arrow,
                type_params: ft.type_params.clone(),
                type_param_defaults: ft.type_param_defaults.clone(),
                type_param_constraints: ft.type_param_constraints.clone(),
            },
            table,
        )
    }

    pub fn with_origin(self, origin: vn_core::Atom, table: &mut CheckerTyTable) -> Self {
        match table.get(self.0) {
            TypeKind::Named(n, None) => Type(table.intern(TypeKind::Named(n, Some(origin)))),
            TypeKind::Generic(n, args, None) => {
                Type(table.intern(TypeKind::Generic(n, args, Some(origin))))
            }
            TypeKind::Named(_, Some(_)) | TypeKind::Generic(_, _, Some(_)) => self,
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => self,
        }
    }
}

fn rest_pack_slots(
    rest_ty: CheckerTyId,
    mapping: &FxHashMap<vn_core::Atom, Type>,
    table: &CheckerTyTable,
) -> Option<Vec<CheckerTyId>> {
    let TypeKind::Named(name, _) = table.get(rest_ty) else {
        return None;
    };
    let packed = mapping.get(&name)?;
    let TypeKind::Tuple(slots) = table.get(packed.0) else {
        return None;
    };
    Some(table.get_list(slots).to_vec())
}
