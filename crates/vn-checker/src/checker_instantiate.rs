use crate::checker::Checker;
use crate::checker_type_inferences::collect_type_inferences;
use crate::generic_substitution::map_generics_cached;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::TypeKind;
use vn_sem::bind::BindResult;
use vn_sem::types::{FunctionType, Type};

impl Checker<'_> {
    pub(crate) fn generic_signature(&self, ty: Type) -> Option<FunctionType> {
        let TypeKind::Fn(id) = self.ty_table.get(ty.0) else {
            return None;
        };
        let signature = self.ty_table.get_function(id);
        (!signature.type_params.is_empty()).then(|| signature.clone())
    }

    fn only_function_member(&mut self, target: Type) -> Option<FunctionType> {
        let target = target.non_nullified(&mut *Arc::make_mut(&mut self.ty_table));
        let members = if let TypeKind::Union(list) = self.ty_table.get(target.0) {
            self.ty_table.get_list(list).to_vec()
        } else {
            vec![target.0]
        };
        let mut functions = members.into_iter().filter_map(|member| {
            if let TypeKind::Fn(id) = self.ty_table.get(member) {
                Some(self.ty_table.get_function(id).clone())
            } else {
                None
            }
        });
        let found = functions.next()?;
        functions.next().is_none().then_some(found)
    }

    pub(crate) fn infer_from_generic_values(
        &mut self,
        values: &[(Type, Type)],
        type_params: &[Arc<str>],
        mapping: &mut FxHashMap<Arc<str>, Type>,
        bind: &BindResult,
    ) {
        for &(param, generic) in values {
            let expected = map_generics_cached(self, &param, mapping);
            let instance = self
                .instantiate_value(generic, expected, bind)
                .unwrap_or(generic);
            collect_type_inferences(
                &param,
                &instance,
                type_params,
                mapping,
                &mut *Arc::make_mut(&mut self.ty_table),
                &bind.interner,
            );
        }
    }

    pub(crate) fn instantiate_value(
        &mut self,
        value: Type,
        target: Type,
        bind: &BindResult,
    ) -> Option<Type> {
        let TypeKind::Union(list) = self.ty_table.get(value.0) else {
            return self.instantiate_function(value, target, bind);
        };
        let members = self.ty_table.get_list(list).to_vec();
        let mut changed = false;
        let mut concrete = Vec::with_capacity(members.len());
        for member in members {
            let member = Type::resolved(member);
            let instance = self.instantiate_function(member, target, bind);
            changed |= instance.is_some();
            concrete.push(instance.unwrap_or(member));
        }
        changed.then(|| Type::union(concrete, &mut Arc::make_mut(&mut self.ty_table)))
    }

    fn instantiate_function(
        &mut self,
        generic: Type,
        target: Type,
        bind: &BindResult,
    ) -> Option<Type> {
        let signature = self.generic_signature(generic)?;
        let expected = self.only_function_member(target)?;
        if !expected.type_params.is_empty() {
            return None;
        }
        let names = signature.type_params.clone();
        let mut mapping = FxHashMap::default();
        for (declared, given) in signature.params.iter().zip(&expected.params) {
            collect_type_inferences(
                &Type::resolved(declared.ty),
                &Type::resolved(given.ty),
                &names,
                &mut mapping,
                &mut *Arc::make_mut(&mut self.ty_table),
                &bind.interner,
            );
        }
        let mut from_return = FxHashMap::default();
        collect_type_inferences(
            &Type::resolved(signature.return_type),
            &Type::resolved(expected.return_type),
            &names,
            &mut from_return,
            &mut *Arc::make_mut(&mut self.ty_table),
            &bind.interner,
        );
        for (name, ty) in from_return {
            mapping.entry(name).or_insert(ty);
        }
        for (at, name) in names.iter().enumerate() {
            if !mapping.contains_key(name) {
                let default = signature.type_param_defaults.get(at).copied().flatten()?;
                mapping.insert(name.clone(), Type::resolved(default));
            }
        }
        for (at, name) in names.iter().enumerate() {
            let Some(constraint) = signature.type_param_constraints.get(at).copied().flatten()
            else {
                continue;
            };
            let bound = map_generics_cached(self, &Type::resolved(constraint), &mapping);
            let chosen = *mapping.get(name)?;
            if !self.types_compatible_cached(&bound, &chosen, Some(bind)) {
                return None;
            }
        }
        let mut concrete = signature;
        concrete.type_params = Vec::new();
        concrete.type_param_defaults = Vec::new();
        concrete.type_param_constraints = Vec::new();
        for param in &mut concrete.params {
            param.ty = map_generics_cached(self, &Type::resolved(param.ty), &mapping).0;
        }
        concrete.return_type =
            map_generics_cached(self, &Type::resolved(concrete.return_type), &mapping).0;
        Some(Type::fn_(concrete, &mut *Arc::make_mut(&mut self.ty_table)))
    }
}
