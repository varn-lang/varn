use crate::checker::Checker;
use vn_core::{BuiltinType, TypeKind};
use vn_sem::bind::{BindResult, BindView};
use vn_sem::types::{DeclKind, Type, TypeContext};

impl<'r> Checker<'r> {
    pub(crate) fn tested_type(&mut self, held: Type, target: Type, bind: &BindResult) -> Type {
        let TypeKind::Named(name, origin) = self.ty_table.get(target.0) else {
            return target;
        };
        let written = self.resolve_bind_atom(bind, name);
        let declared_in = origin.map(|o| self.resolve_bind_atom(bind, o));
        let arity = BindView::new(bind, self.resolver)
            .type_param_names(&written, declared_in.as_deref())
            .map_or(0, |params| params.len());
        if arity == 0 {
            return target;
        }
        let collection = [BuiltinType::Array, BuiltinType::Map, BuiltinType::Set]
            .into_iter()
            .find(|kind| kind.name() == written.as_ref());
        let declared: Vec<Type> = match collection {
            Some(kind) => self.collections_in(held, kind),
            None => self
                .instances_in(held)
                .into_iter()
                .filter(|instance| self.instance_name(*instance) == Some((name, origin)))
                .collect(),
        };
        if !declared.is_empty() {
            return Type::union(declared, std::sync::Arc::make_mut(&mut self.ty_table));
        }
        let table = std::sync::Arc::make_mut(&mut self.ty_table);
        let args = table.intern_list(&vec![Type::Undetermined.0; arity]);
        Type::resolved(table.intern(TypeKind::Generic(name, args, origin)))
    }

    fn collections_in(&self, held: Type, wanted: BuiltinType) -> Vec<Type> {
        let members = if let TypeKind::Union(list) = self.ty_table.get(held.0) {
            self.ty_table.get_list(list).to_vec()
        } else {
            vec![held.0]
        };
        members
            .into_iter()
            .map(Type::resolved)
            .filter(|member| {
                if matches!(self.ty_table.get(member.0), TypeKind::Array(_)) {
                    return wanted == BuiltinType::Array;
                }
                member
                    .builtin_of(&self.ty_table)
                    .is_some_and(|b| b.mutable_counterpart().unwrap_or(b) == wanted)
            })
            .collect()
    }

    pub(crate) fn is_another_collection(
        &mut self,
        held: Type,
        target: Type,
        bind: &BindResult,
    ) -> bool {
        let held = held.non_nullified(std::sync::Arc::make_mut(&mut self.ty_table));
        let target = target.non_nullified(std::sync::Arc::make_mut(&mut self.ty_table));
        let same_kind = self
            .collection_kind(held)
            .is_some_and(|kind| self.collection_kind(target) == Some(kind));
        same_kind
            && self.open_parameters(held, bind).is_empty()
            && self.open_parameters(target, bind).is_empty()
            && !(self.types_compatible_cached(&target, &held, Some(bind))
                && self.types_compatible_cached(&held, &target, Some(bind)))
    }

    fn collection_kind(&self, ty: Type) -> Option<BuiltinType> {
        if matches!(self.ty_table.get(ty.0), TypeKind::Array(_)) {
            return Some(BuiltinType::Array);
        }
        ty.builtin_of(&self.ty_table)
            .filter(|_| self.is_structural_generic(ty))
    }

    pub(crate) fn unproven_instance(
        &mut self,
        held: Type,
        target: Type,
        bind: &BindResult,
    ) -> Option<Type> {
        let declared = self.instances_in(held);
        self.instances_in(target).into_iter().find(|node| {
            self.has_erased_arguments(*node, bind) && !self.proves(&declared, *node, bind)
        })
    }

    fn proves(&mut self, declared: &[Type], node: Type, bind: &BindResult) -> bool {
        let name = self.instance_name(node);
        let same_class: Vec<Type> = declared
            .iter()
            .copied()
            .filter(|other| self.instance_name(*other) == name)
            .collect();
        if !same_class.is_empty() {
            return same_class.iter().all(|other| *other == node);
        }
        declared
            .iter()
            .any(|other| self.types_compatible_cached(other, &node, Some(bind)))
    }

    fn has_erased_arguments(&mut self, node: Type, bind: &BindResult) -> bool {
        let TypeKind::Generic(name, args, origin) = self.ty_table.get(node.0) else {
            return false;
        };
        let unclaimed = self
            .ty_table
            .get_list(args)
            .iter()
            .all(|arg| *arg == Type::Undetermined.0);
        let read_only = matches!(
            node.builtin_of(&self.ty_table),
            Some(
                BuiltinType::Task
                    | BuiltinType::Range
                    | BuiltinType::Generator
                    | BuiltinType::AsyncGenerator
            )
        ) && self
            .ty_table
            .get_list(args)
            .iter()
            .all(|arg| *arg == Type::Unknown.0);
        if unclaimed || read_only || self.is_structural_generic(node) {
            return false;
        }
        let name = self.resolve_bind_atom(bind, name);
        let origin = origin.map(|o| self.resolve_bind_atom(bind, o));
        BindView::new(bind, self.resolver)
            .type_members(DeclKind::Interface, &name, origin.as_deref())
            .is_none()
    }

    fn is_structural_generic(&self, node: Type) -> bool {
        matches!(
            node.builtin_of(&self.ty_table),
            Some(BuiltinType::Map | BuiltinType::Set | BuiltinType::Array)
        )
    }

    fn instance_name(&self, ty: Type) -> Option<(vn_core::Atom, Option<vn_core::Atom>)> {
        match self.ty_table.get(ty.0) {
            TypeKind::Generic(name, _, origin) => Some((name, origin)),
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Named(..)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => None,
        }
    }

    fn instances_in(&self, ty: Type) -> Vec<Type> {
        let mut found = Vec::new();
        let mut pending = vec![ty.0];
        while let Some(next) = pending.pop() {
            match self.ty_table.get(next) {
                TypeKind::Generic(_, args, _) => {
                    let node = Type::resolved(next);
                    found.push(node);
                    if self.is_structural_generic(node) {
                        pending.extend_from_slice(self.ty_table.get_list(args));
                    }
                }
                TypeKind::Array(element) => pending.push(element),
                TypeKind::Union(list) | TypeKind::Tuple(list) => {
                    pending.extend_from_slice(self.ty_table.get_list(list));
                }
                TypeKind::Primitive(_)
                | TypeKind::Unique(..)
                | TypeKind::Literal(_)
                | TypeKind::This
                | TypeKind::Named(..)
                | TypeKind::Fn(_)
                | TypeKind::Record(_)
                | TypeKind::Interface(_)
                | TypeKind::EnumVariant { .. }
                | TypeKind::TypePredicate { .. } => {}
            }
        }
        found
    }
}
