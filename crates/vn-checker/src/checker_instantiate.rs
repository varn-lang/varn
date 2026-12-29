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

    pub(crate) fn generalize_residual(
        &mut self,
        returned: Type,
        callee: &FunctionType,
        mapping: &FxHashMap<Arc<str>, Type>,
    ) -> Type {
        let TypeKind::Fn(id) = self.ty_table.get(returned.0) else {
            return returned;
        };
        let mut function = self.ty_table.get_function(id).clone();
        for (at, name) in callee.type_params.iter().enumerate() {
            let own = Type::named(name.to_string(), &mut *Arc::make_mut(&mut self.ty_table));
            let open = mapping.get(name).is_none_or(|held| *held == own);
            if !open
                || function.type_params.contains(name)
                || !self.mentions_type_param(returned, name)
            {
                continue;
            }
            function.type_params.push(name.clone());
            function
                .type_param_defaults
                .push(callee.type_param_defaults.get(at).copied().flatten());
            function
                .type_param_constraints
                .push(callee.type_param_constraints.get(at).copied().flatten());
        }
        if function.type_params.len() == self.ty_table.get_function(id).type_params.len() {
            return returned;
        }
        Type::fn_(function, &mut *Arc::make_mut(&mut self.ty_table))
    }

    pub(crate) fn reject_deferred_open_result(
        &mut self,
        callee: &FunctionType,
        mapping: &FxHashMap<Arc<str>, Type>,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        let returned = map_generics_cached(self, &Type::resolved(callee.return_type), mapping);
        let opened = self.generalize_residual(returned, callee, mapping);
        if opened == returned {
            return;
        }
        let Some(signature) = self.generic_signature(opened) else {
            return;
        };
        let view = vn_sem::bind::BindView::new(bind, self.resolver);
        if !vn_sem::compat::defers_open_types(
            Type::resolved(signature.return_type),
            &signature.type_params,
            &view,
            &self.ty_table,
        ) {
            return;
        }
        let shown = Type::resolved(signature.return_type).display(&self.ty_table, &bind.interner);
        self.emit(
            vn_core::Diagnostic::error(
                vn_core::ErrorCode::TypeArgInferenceFailed,
                format!(
                    "this call leaves '{}' open, and '{shown}' holds code that runs later and needs it: write the type arguments of the call, as in `f<Type>(...)`",
                    signature.type_params.join("', '")
                ),
            )
            .with_range(range),
        );
    }

    fn is_open_variable(&self, ty: vn_sem::types::CheckerTyId, open: &[Arc<str>]) -> bool {
        matches!(
            self.ty_table.get(ty),
            TypeKind::Named(name, None)
                if open.iter().any(|param| self.ty_table.name(name) == Some(param.as_ref()))
        )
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
                .instantiate_value(generic, expected, type_params, bind)
                .unwrap_or(generic);
            collect_type_inferences(
                &param,
                &instance,
                type_params,
                mapping,
                &mut *Arc::make_mut(&mut self.ty_table),
            );
        }
    }

    pub(crate) fn instantiate_value(
        &mut self,
        value: Type,
        target: Type,
        open: &[Arc<str>],
        bind: &BindResult,
    ) -> Option<Type> {
        let TypeKind::Union(list) = self.ty_table.get(value.0) else {
            return self.instantiate_function(value, target, open, bind);
        };
        let members = self.ty_table.get_list(list).to_vec();
        let mut changed = false;
        let mut concrete = Vec::with_capacity(members.len());
        for member in members {
            let member = Type::resolved(member);
            let instance = self.instantiate_function(member, target, open, bind);
            changed |= instance.is_some();
            concrete.push(instance.unwrap_or(member));
        }
        changed.then(|| Type::union(concrete, &mut Arc::make_mut(&mut self.ty_table)))
    }

    fn instantiate_function(
        &mut self,
        generic: Type,
        target: Type,
        open: &[Arc<str>],
        bind: &BindResult,
    ) -> Option<Type> {
        self.instantiate_function_chosen(generic, target, open, bind)
            .map(|(instance, _)| instance)
    }

    pub(crate) fn instantiate_function_chosen(
        &mut self,
        generic: Type,
        target: Type,
        open: &[Arc<str>],
        bind: &BindResult,
    ) -> Option<(Type, Vec<Type>)> {
        let signature = self.generic_signature(generic)?;
        let expected = self.only_function_member(target)?;
        if !expected.type_params.is_empty() {
            return None;
        }
        let names = signature.type_params.clone();
        let mut mapping = FxHashMap::default();
        for settled in [true, false] {
            let mut from_params = FxHashMap::default();
            for (declared, given) in signature.params.iter().zip(&expected.params) {
                if self.is_open_variable(given.ty, open) == settled {
                    continue;
                }
                collect_type_inferences(
                    &Type::resolved(declared.ty),
                    &Type::resolved(given.ty),
                    &names,
                    &mut from_params,
                    &mut *Arc::make_mut(&mut self.ty_table),
                );
            }
            let mut from_return = FxHashMap::default();
            if self.is_open_variable(expected.return_type, open) != settled {
                collect_type_inferences(
                    &Type::resolved(signature.return_type),
                    &Type::resolved(expected.return_type),
                    &names,
                    &mut from_return,
                    &mut *Arc::make_mut(&mut self.ty_table),
                );
            }
            for (name, ty) in from_params.into_iter().chain(from_return) {
                mapping.entry(name).or_insert(ty);
            }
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
        let chosen: Vec<Type> = names.iter().map(|name| mapping[name]).collect();
        let mut concrete = signature;
        concrete.type_params = Vec::new();
        concrete.type_param_defaults = Vec::new();
        concrete.type_param_constraints = Vec::new();
        for param in &mut concrete.params {
            param.ty = map_generics_cached(self, &Type::resolved(param.ty), &mapping).0;
        }
        concrete.return_type =
            map_generics_cached(self, &Type::resolved(concrete.return_type), &mapping).0;
        Some((
            Type::fn_(concrete, &mut *Arc::make_mut(&mut self.ty_table)),
            chosen,
        ))
    }
}
