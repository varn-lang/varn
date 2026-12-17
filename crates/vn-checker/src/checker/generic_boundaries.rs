use super::Checker;
use std::collections::BTreeSet;
use vn_core::{Atom, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::scope::ScopeKind;
use vn_sem::symbol::SymbolKind;
use vn_sem::types::Type;

impl Checker<'_> {
    pub(crate) fn reaches_interface(&self, ty: Type, bind: &BindResult) -> bool {
        use vn_sem::types::{DeclKind, TypeContext};
        let view = vn_sem::bind::BindView::new(bind, self.resolver);
        let mut pending = vec![ty];
        let mut seen = BTreeSet::new();
        while let Some(ty) = pending.pop() {
            if !seen.insert(ty.0) {
                continue;
            }
            let named = match self.ty_table.get(ty.0) {
                TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin) => {
                    Some((name, origin))
                }
                TypeKind::Primitive(_)
                | TypeKind::Literal(_)
                | TypeKind::This
                | TypeKind::Array(_)
                | TypeKind::Union(_)
                | TypeKind::Tuple(_)
                | TypeKind::Unique(..)
                | TypeKind::Fn(_)
                | TypeKind::Record(_)
                | TypeKind::Interface(_)
                | TypeKind::EnumVariant { .. }
                | TypeKind::TypePredicate { .. } => None,
            };
            if let Some((name, origin)) = named {
                let name = self.resolve_bind_atom(bind, name);
                let origin = origin.map(|o| self.resolve_bind_atom(bind, o));
                if view
                    .type_members(DeclKind::Interface, &name, origin.as_deref())
                    .is_some()
                {
                    return true;
                }
            }
            pending.extend(ty.components(&self.ty_table));
        }
        false
    }

    pub(crate) fn reaches_checked_struct(&self, ty: Type, bind: &BindResult) -> bool {
        use vn_sem::types::{ClassMemberKind, DeclKind, TypeContext};
        let view = vn_sem::bind::BindView::new(bind, self.resolver);
        let mut pending = vec![ty];
        let mut seen = BTreeSet::new();
        while let Some(ty) = pending.pop() {
            if !seen.insert(ty.0) {
                continue;
            }
            if let TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin) =
                self.ty_table.get(ty.0)
            {
                let name = self.resolve_bind_atom(bind, name);
                let origin = origin.map(|o| self.resolve_bind_atom(bind, o));
                if let Some(entry) = view.class_entry(&name, origin.as_deref()) {
                    if entry.is_struct && entry.declares_constructor {
                        return true;
                    }
                    pending.extend(
                        view.type_members(DeclKind::Class, &name, origin.as_deref())
                            .into_iter()
                            .flatten()
                            .filter(|m| !m.is_static && m.kind == ClassMemberKind::Property)
                            .map(|m| m.ty),
                    );
                }
            }
            pending.extend(ty.components(&self.ty_table));
        }
        false
    }

    pub(crate) fn reaches_unknown(&self, ty: Type) -> bool {
        let mut pending = vec![ty];
        let mut seen = BTreeSet::new();
        while let Some(ty) = pending.pop() {
            if !seen.insert(ty.0) {
                continue;
            }
            if ty == Type::Unknown {
                return true;
            }
            pending.extend(ty.components(&self.ty_table));
        }
        false
    }

    pub(crate) fn open_parameters(&self, ty: Type, bind: &BindResult) -> BTreeSet<Atom> {
        let mut pending = vec![ty];
        let mut seen = BTreeSet::new();
        let mut out = BTreeSet::new();
        while let Some(ty) = pending.pop() {
            if !seen.insert(ty.0) {
                continue;
            }
            if let TypeKind::Named(name, None) = self.ty_table.get(ty.0) {
                let scoped = bind
                    .scopes
                    .get(self.cursor.current_scope)
                    .resolve(name, &bind.scopes)
                    .is_some_and(|sid| bind.arena.get(sid).kind == SymbolKind::TypeParameter);
                if scoped
                    || self
                        .generics
                        .active_type_params
                        .contains(self.resolve_bind_atom(bind, name).as_ref())
                {
                    out.insert(name);
                }
            }
            pending.extend(ty.components(&self.ty_table));
        }
        out
    }

    pub(crate) fn unchecked_generic_conversion(
        &self,
        target: Type,
        given: Type,
        bind: &BindResult,
    ) -> bool {
        if target.0 == given.0 || self.open_parameters(target, bind).is_empty() {
            return false;
        }
        let mut pending = vec![given];
        let mut seen = BTreeSet::new();
        while let Some(ty) = pending.pop() {
            if !seen.insert(ty.0) {
                continue;
            }
            if ty.is_error() {
                return true;
            }
            pending.extend(ty.components(&self.ty_table));
        }
        false
    }

    pub(crate) fn can_defer_decoder_return(&self, returned: Type, bind: &BindResult) -> bool {
        if self.cursor.in_async || matches!(self.ty_table.get(returned.0), TypeKind::Generic(..)) {
            return false;
        }
        let params = self.open_parameters(returned, bind);
        if params.is_empty() {
            return false;
        }
        let mut scope_id = self.cursor.current_scope;
        let scope = loop {
            let scope = bind.scopes.get(scope_id);
            if scope.kind == ScopeKind::Function {
                break scope;
            }
            let Some(parent) = scope.parent else {
                return false;
            };
            scope_id = parent;
        };
        if !params.iter().all(|name| {
            scope
                .lookup(*name)
                .is_some_and(|sid| bind.arena.get(sid).kind == SymbolKind::TypeParameter)
        }) {
            return false;
        }
        !scope.ordered.iter().any(|sid| {
            let symbol = bind.arena.get(*sid);
            symbol.kind == SymbolKind::Parameter
                && symbol
                    .ty
                    .is_some_and(|ty| !self.open_parameters(ty, bind).is_disjoint(&params))
        })
    }
}
