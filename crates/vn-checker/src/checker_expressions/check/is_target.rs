use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use std::sync::Arc;
use vn_core::ast::{ExprId, TypeNode};
use vn_core::source::SourceRange;
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::{BindResult, BindView};
use vn_sem::types::{Type, TypeContext};

impl<'r> Checker<'r> {
    pub(super) fn check_is_target(
        &mut self,
        type_ann: &TypeNode,
        range: SourceRange,
        bind: &BindResult,
    ) {
        if let Some(name) = self.tested_unique(type_ann, bind) {
            self.emit(
                Diagnostic::error(
                    ErrorCode::IsNeedsRuntimeType,
                    format!(
                        "`is` cannot test '{name}': a `unique` type is its base type at run time"
                    ),
                )
                .with_range(range),
            );
            return;
        }
        if !self.is_shape_only(type_ann, bind) {
            return;
        }
        self.emit(
            Diagnostic::error(
                ErrorCode::IsNeedsRuntimeType,
                "`is` tests a class, an enum, a builtin type or a union of them; an interface or a record has no identity at run time: validate its shape with `as`",
            )
            .with_range(range),
        );
    }

    pub(super) fn check_is_ever_true(
        &mut self,
        rec: &mut Recorder,
        expression: ExprId,
        type_ann: &TypeNode,
        range: SourceRange,
        bind: &BindResult,
    ) {
        let held = self.infer_type(rec, expression, bind);
        let held = if held == Type::Undetermined {
            Type::Unknown
        } else {
            held
        };
        let target = self.resolve_type_node_cached(type_ann, bind);
        if held.is_error() || target.is_error() {
            return;
        }
        let target = self.tested_type(held, target, bind);
        if let Some(name) = self.erased_type_param(held, target, bind) {
            self.emit(
                Diagnostic::error(
                    ErrorCode::IsNeedsRuntimeType,
                    format!("`is` cannot test '{name}': a type parameter is erased at run time"),
                )
                .with_range(range),
            );
            return;
        }
        if !self.types_compatible_cached(&target, &held, Some(bind))
            && let Some(instance) = self.unproven_instance(held, target, bind)
        {
            let instance_s = instance.display(&self.ty_table, &bind.interner);
            self.emit(
                Diagnostic::error(
                    ErrorCode::IsNeedsRuntimeType,
                    format!(
                        "`is` cannot test '{instance_s}': type arguments are erased at run time; test the name without arguments"
                    ),
                )
                .with_range(range),
            );
            return;
        }
        if let Some(other) = self.indistinguishable_width(held, target) {
            let target_s = target.display(&self.ty_table, &bind.interner);
            let other_s = other.display(&self.ty_table, &bind.interner);
            self.emit(
                Diagnostic::error(
                    ErrorCode::IsNeedsRuntimeType,
                    format!(
                        "`is {target_s}` cannot tell it from '{other_s}': a number carries no width at run time"
                    ),
                )
                .with_range(range),
            );
            return;
        }
        let exact = |checker: &Self, ty: Type| match checker.ty_table.get(ty.0) {
            TypeKind::Primitive(_) | TypeKind::Unique(..) => true,
            TypeKind::Named(..) => checker.is_class_instance(ty, bind),
            TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Generic(..)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => false,
        };
        let another = self.is_another_collection(held, target, bind);
        if !another && (!exact(self, held) || !exact(self, target)) {
            return;
        }
        let comparable = self.types_compatible_cached(&target, &held, Some(bind))
            || self.types_compatible_cached(&held, &target, Some(bind));
        if comparable && !another {
            return;
        }
        let held_s = held.display(&self.ty_table, &bind.interner);
        let target_s = target.display(&self.ty_table, &bind.interner);
        self.emit(
            Diagnostic::error(
                ErrorCode::IsNeverTrue,
                format!(
                    "this `is` test can never be true: a '{held_s}' can never be a '{target_s}'"
                ),
            )
            .with_range(range),
        );
    }

    fn indistinguishable_width(&self, held: Type, target: Type) -> Option<Type> {
        let tested = target.num_kind()?;
        let TypeKind::Union(list) = self.ty_table.get(held.0) else {
            return None;
        };
        self.ty_table
            .get_list(list)
            .iter()
            .map(|member| Type::resolved(*member))
            .find(|member| {
                member.num_kind().is_some_and(|kind| {
                    kind != tested
                        && vn_core::RuntimeKind::of_num(kind)
                            == vn_core::RuntimeKind::of_num(tested)
                })
            })
    }

    fn erased_type_param(
        &mut self,
        held: Type,
        target: Type,
        bind: &BindResult,
    ) -> Option<Arc<str>> {
        let mut params: Vec<Arc<str>> = self.generics.active_type_params.iter().cloned().collect();
        params.sort();
        let name = params
            .into_iter()
            .find(|name| self.mentions_type_param(target, name))?;
        let bare = match self.ty_table.get(target.0) {
            TypeKind::Named(named, _) => self
                .generics
                .active_type_params
                .contains(&*self.resolve_bind_atom(bind, named)),
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Generic(..)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => false,
        };
        let declared = held == target
            || matches!(self.ty_table.get(held.0), TypeKind::Union(list)
                if self.ty_table.get_list(list).contains(&target.0));
        (bare || !declared).then_some(name)
    }

    fn tested_unique(&mut self, type_ann: &TypeNode, bind: &BindResult) -> Option<String> {
        let ty = self.resolve_type_node_cached(type_ann, bind);
        let members = if let TypeKind::Union(list) = self.ty_table.get(ty.0) {
            self.ty_table.get_list(list).to_vec()
        } else {
            vec![ty.0]
        };
        members
            .into_iter()
            .find(|member| matches!(self.ty_table.get(*member), TypeKind::Unique(..)))
            .map(|member| {
                Type::resolved(member)
                    .display(&self.ty_table, &bind.interner)
                    .to_string()
            })
    }

    fn is_shape_only(&mut self, type_ann: &TypeNode, bind: &BindResult) -> bool {
        let ty = self.resolve_type_node_cached(type_ann, bind);
        match self.ty_table.get(ty.0) {
            TypeKind::Record(_) | TypeKind::Interface(_) => true,
            TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin) => {
                let name = self.resolve_bind_atom(bind, name);
                let origin = origin.map(|o| self.resolve_bind_atom(bind, o));
                let view = BindView::new(bind, self.resolver);
                if view
                    .type_members(vn_sem::types::DeclKind::Class, &name, origin.as_deref())
                    .is_some()
                {
                    return false;
                }
                if view
                    .type_members(vn_sem::types::DeclKind::Interface, &name, origin.as_deref())
                    .is_some()
                {
                    return true;
                }
                view.resolve_type_alias(&name, origin.as_deref())
                    .is_some_and(|expanded| {
                        matches!(
                            self.ty_table.get(expanded.0),
                            TypeKind::Record(_) | TypeKind::Interface(_)
                        )
                    })
            }
            TypeKind::Union(members) => {
                let members = self.ty_table.get_list(members).to_vec();
                members.into_iter().any(|member| {
                    matches!(
                        self.ty_table.get(member),
                        TypeKind::Record(_) | TypeKind::Interface(_)
                    )
                })
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => false,
        }
    }
}
