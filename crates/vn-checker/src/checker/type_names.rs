use super::Checker;
use std::sync::Arc;
use vn_core::ast::{ClassDecl, ClassMember, Param, TypeAliasDecl, TypeNode, TypeParam};
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::{BindResult, BindView};
use vn_sem::types::TypeContext;

enum AliasCycle {
    Plain,
    Expanding,
}

impl<'r> Checker<'r> {
    pub(crate) fn check_type_alias(&mut self, alias: &TypeAliasDecl, bind: &BindResult) {
        self.with_type_params(&alias.type_params, bind, |checker| {
            checker.check_type_names(&alias.alias, bind);
        });
        let name = bind.interner.resolve(alias.id).to_owned();
        let (code, detail) = match self.alias_reaches(&alias.alias, &name, bind, &mut Vec::new()) {
            Some(AliasCycle::Plain) => (
                ErrorCode::CircularTypeReference,
                "refers to itself with nothing between",
            ),
            Some(AliasCycle::Expanding) => (
                ErrorCode::InfiniteTypeExpansion,
                "expands without end: it refers to itself with other type arguments",
            ),
            None => return,
        };
        self.infer.unknown_type_names.insert(alias.id);
        self.emit(
            Diagnostic::error(code, format!("type alias '{name}' {detail}"))
                .with_range(alias.alias.range),
        );
    }

    fn alias_reaches(
        &self,
        node: &TypeNode,
        target: &str,
        bind: &BindResult,
        seen: &mut Vec<String>,
    ) -> Option<AliasCycle> {
        match &node.kind {
            TypeKind::Named(path, ()) | TypeKind::Generic(path, _, ()) => {
                let text = path.dotted(&bind.interner);
                let generic = matches!(node.kind, TypeKind::Generic(..));
                if text == target {
                    return Some(if generic {
                        AliasCycle::Expanding
                    } else {
                        AliasCycle::Plain
                    });
                }
                if seen.contains(&text) {
                    return None;
                }
                seen.push(text.clone());
                let view = BindView::new(bind, self.resolver).at(self.cursor.current_scope);
                let (_, body) = view.get_alias_node(&text)?;
                self.alias_reaches(&body, target, bind, seen)
            }
            TypeKind::Union(members) => members
                .iter()
                .find_map(|member| self.alias_reaches(member, target, bind, seen)),
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => None,
        }
    }

    pub(crate) fn check_type_names(&mut self, node: &TypeNode, bind: &BindResult) -> bool {
        if self.has_literal_container(node, bind) {
            self.emit(
                Diagnostic::error(
                    ErrorCode::InvalidTypeAnnotation,
                    "literal types cannot be container element or key/value types",
                )
                .with_range(node.range),
            );
            return false;
        }
        match &node.kind {
            TypeKind::Named(path, ()) => {
                let known = self.check_type_name(path, node, bind);
                if known {
                    self.check_type_argument_count(path, 0, node, bind);
                }
                known
            }
            TypeKind::Generic(path, args, ()) => {
                let mut known = self.check_type_name(path, node, bind);
                if known {
                    self.check_type_argument_count(path, args.len(), node, bind);
                }
                for arg in args {
                    known &= self.check_type_names(arg, bind);
                }
                known
            }
            TypeKind::Array(inner) => self.check_type_names(inner, bind),
            TypeKind::Union(members) | TypeKind::Tuple(members) => {
                let mut known = true;
                for member in members {
                    known &= self.check_type_names(member, bind);
                }
                known
            }
            TypeKind::This => {
                self.reject_this_type(node);
                false
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => true,
        }
    }

    pub(crate) fn check_tested_type_names(&mut self, node: &TypeNode, bind: &BindResult) -> bool {
        match &node.kind {
            TypeKind::Named(path, ()) | TypeKind::Generic(path, _, ()) => {
                self.check_type_name(path, node, bind)
            }
            TypeKind::Union(members) => {
                let mut known = true;
                for member in members {
                    known &= self.check_tested_type_names(member, bind);
                }
                known
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => self.check_type_names(node, bind),
        }
    }

    fn check_type_argument_count(
        &mut self,
        path: &vn_core::ast::QualifiedName,
        given: usize,
        node: &TypeNode,
        bind: &BindResult,
    ) {
        let text = path.dotted(&bind.interner);
        let view = BindView::new(bind, self.resolver).at(self.cursor.current_scope);
        let Some(defaults) = view.generic_defaults(&text) else {
            return;
        };
        let accepted = defaults.len();
        let required = defaults.iter().filter(|(_, d)| d.is_none()).count();
        if given >= required && given <= accepted {
            return;
        }
        let expected = if required == accepted {
            accepted.to_string()
        } else {
            format!("{required} to {accepted}")
        };
        self.emit(
            Diagnostic::error(
                ErrorCode::WrongTypeArgCount,
                format!("wrong number of type arguments for '{text}': expected {expected} but got {given}"),
            )
            .with_range(node.range),
        );
    }

    fn has_literal_container(&mut self, node: &TypeNode, bind: &BindResult) -> bool {
        let view = BindView::new(bind, self.resolver).at(self.cursor.current_scope);
        let root = vn_sem::resolve::resolve_type_node(
            node,
            Some(&view),
            &mut *std::sync::Arc::make_mut(&mut self.ty_table),
        );
        let table = &self.ty_table;
        let mut pending = vec![root];
        let mut visited = std::collections::BTreeSet::new();
        while let Some(ty) = pending.pop() {
            let ty = vn_sem::resolve::expand_alias(ty, Some(&view), table);
            if !visited.insert(ty.0) {
                continue;
            }
            if let Some(
                kind @ (vn_core::BuiltinType::Array
                | vn_core::BuiltinType::Map
                | vn_core::BuiltinType::Set),
            ) = ty.builtin_of(table)
            {
                let count = if kind == vn_core::BuiltinType::Map {
                    2
                } else {
                    1
                };
                for i in 0..count {
                    let arg =
                        vn_sem::resolve::expand_alias(ty.builtin_arg(i, table), Some(&view), table);
                    if matches!(table.get(arg.0), TypeKind::Literal(_)) {
                        return true;
                    }
                }
            }
            pending.extend(ty.components(table));
        }
        false
    }

    fn check_type_name(
        &mut self,
        path: &vn_core::ast::QualifiedName,
        node: &TypeNode,
        bind: &BindResult,
    ) -> bool {
        let text: Arc<str> = Arc::from(path.dotted(&bind.interner).as_str());
        if TypeKind::<(), (), (), (), (), (), (), ()>::of_primitive_name(&text).is_some()
            || text.as_ref() == vn_core::well_known::RECORD
            || self.generics.active_type_params.contains(text.as_ref())
        {
            return true;
        }
        if self
            .generics
            .static_hidden_type_params
            .contains(text.as_ref())
        {
            self.emit(
                Diagnostic::error(
                    ErrorCode::InvalidTypeAnnotation,
                    format!(
                        "'{text}' is a type parameter of the class instance: a static member has no instance, so it declares its own, as `static make<{text}>(...)`"
                    ),
                )
                .with_range(node.range),
            );
            return false;
        }
        let scope = bind.scopes.get(self.cursor.current_scope);
        if path
            .simple()
            .is_some_and(|name| scope.resolve(name, &bind.scopes).is_some())
        {
            return true;
        }
        let view = BindView::new(bind, self.resolver).at(self.cursor.current_scope);
        if view.resolve_symbol(&text).is_some() || view.get_alias_node(&text).is_some() {
            return true;
        }
        let table = std::sync::Arc::make_mut(&mut self.ty_table);
        let segments: Vec<Arc<str>> = path
            .segments
            .iter()
            .map(|segment| Arc::from(bind.interner.resolve(segment.name)))
            .collect();
        if vn_sem::resolve::qualified_type(&segments, Some(&view), table).is_some() {
            return true;
        }
        let unknown = match path.simple() {
            Some(name) => name,
            None => table.intern_name(&text),
        };
        self.infer.unknown_type_names.insert(unknown);
        let message = vn_core::ForeignForm::of_type_name(&text).map_or_else(
            || format!("unknown type: {text}"),
            |form| form.message_as(&text),
        );
        self.emit(Diagnostic::error(ErrorCode::UnknownSymbol, message).with_range(node.range));
        false
    }

    fn with_type_params(
        &mut self,
        type_params: &[TypeParam],
        bind: &BindResult,
        body: impl FnOnce(&mut Self),
    ) {
        let mut injected: Vec<Arc<str>> = Vec::new();
        for tp in type_params {
            let name: Arc<str> = Arc::from(bind.interner.resolve(tp.name));
            if self.generics.active_type_params.insert(name.clone()) {
                injected.push(name);
            }
        }
        for tp in type_params {
            if let Some(constraint) = &tp.constraint {
                self.check_type_names(constraint, bind);
            }
            if let Some(default) = &tp.default {
                self.check_type_names(default, bind);
            }
        }
        body(self);
        for name in injected {
            self.generics.active_type_params.remove(name.as_ref());
        }
    }

    pub(crate) fn check_signature_type_names(
        &mut self,
        type_params: &[TypeParam],
        params: &[Param],
        return_type: Option<&TypeNode>,
        bind: &BindResult,
    ) {
        self.with_type_params(type_params, bind, |checker| {
            for param in params {
                if let Some(ann) = &param.type_ann {
                    checker.check_type_names(ann, bind);
                }
            }
            if let Some(ret) = return_type {
                checker.check_type_names(ret, bind);
            }
        });
    }

    pub(crate) fn check_class_type_names(&mut self, class: &ClassDecl, bind: &BindResult) {
        self.with_type_params(&class.type_params, bind, |checker| {
            for member in &class.body {
                let hidden = checker.hide_class_type_params_in_static(class, member, bind);
                match member {
                    ClassMember::Constructor { params, .. } => {
                        checker.check_signature_type_names(&[], params, None, bind);
                    }
                    ClassMember::Method {
                        type_params,
                        params,
                        return_type,
                        modifiers,
                        ..
                    } => checker.check_signature_type_names(
                        type_params,
                        params,
                        return_type.as_ref().filter(|ret| {
                            modifiers.is_static || !matches!(ret.kind, TypeKind::This)
                        }),
                        bind,
                    ),
                    ClassMember::Property { type_ann, .. } => {
                        if let Some(ann) = type_ann {
                            checker.check_type_names(ann, bind);
                        }
                    }
                    ClassMember::Field { type_ann, .. } => {
                        checker.check_type_names(type_ann, bind);
                    }
                    ClassMember::Getter { return_type, .. } => {
                        if let Some(ret) = return_type {
                            checker.check_type_names(ret, bind);
                        }
                    }
                    ClassMember::Setter { param, .. } => {
                        checker.check_signature_type_names(
                            &[],
                            std::slice::from_ref(param),
                            None,
                            bind,
                        );
                    }
                }
                checker.restore_class_type_params(hidden);
            }
        });
    }

    pub(crate) fn hide_class_type_params_in_static(
        &mut self,
        class: &ClassDecl,
        member: &ClassMember,
        bind: &BindResult,
    ) -> Vec<(Arc<str>, bool)> {
        let is_static = match member {
            ClassMember::Method { modifiers, .. }
            | ClassMember::Property { modifiers, .. }
            | ClassMember::Getter { modifiers, .. }
            | ClassMember::Setter { modifiers, .. } => modifiers.is_static,
            ClassMember::Constructor { .. } | ClassMember::Field { .. } => false,
        };
        if !is_static {
            return Vec::new();
        }
        let own: &[TypeParam] = match member {
            ClassMember::Method { type_params, .. } => type_params,
            ClassMember::Property { .. }
            | ClassMember::Getter { .. }
            | ClassMember::Setter { .. }
            | ClassMember::Constructor { .. }
            | ClassMember::Field { .. } => &[],
        };
        let mut hidden = Vec::new();
        for tp in &class.type_params {
            if own.iter().any(|o| o.name == tp.name) {
                continue;
            }
            let name: Arc<str> = Arc::from(bind.interner.resolve(tp.name));
            let was_active = self.generics.active_type_params.remove(name.as_ref());
            self.generics.static_hidden_type_params.insert(name.clone());
            hidden.push((name, was_active));
        }
        hidden
    }

    pub(crate) fn restore_class_type_params(&mut self, hidden: Vec<(Arc<str>, bool)>) {
        for (name, was_active) in hidden {
            self.generics
                .static_hidden_type_params
                .remove(name.as_ref());
            if was_active {
                self.generics.active_type_params.insert(name);
            }
        }
    }
}
