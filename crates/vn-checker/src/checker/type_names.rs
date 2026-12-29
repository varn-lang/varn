use super::Checker;
use std::sync::Arc;
use vn_core::ast::{ClassDecl, ClassMember, Param, TypeAliasDecl, TypeNode, TypeParam};
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::{BindResult, BindView};
use vn_sem::types::TypeContext;
mod classes;

enum AliasCycle {
    Plain,
    Expanding,
}

impl<'r> Checker<'r> {
    pub(crate) fn check_type_alias(
        &mut self,
        rec: &mut super::recorder::Recorder,
        alias: &TypeAliasDecl,
        bind: &BindResult,
    ) {
        if let Some(scope) = bind
            .scopes
            .get(self.cursor.current_scope)
            .resolve(alias.id, &bind.scopes)
            .and_then(|id| bind.arena.get(id).type_params_scope)
        {
            let (start, end) = (alias.range.start.offset, alias.range.end.offset);
            self.record_scope_span(rec, start, end, scope);
        }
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
        if text == vn_core::well_known::RECORD && view.symbol_kind(&text).is_none() {
            return;
        }
        let segments: Vec<Arc<str>> = path
            .segments
            .iter()
            .map(|segment| Arc::from(bind.interner.resolve(segment.name)))
            .collect();
        let table = std::sync::Arc::make_mut(&mut self.ty_table);
        let Some(defaults) = vn_sem::resolve::declared_type_params(&segments, Some(&view), table)
        else {
            if given > 0 {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::WrongTypeArgCount,
                        format!("'{text}' takes no type arguments"),
                    )
                    .with_range(node.range),
                );
            }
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
