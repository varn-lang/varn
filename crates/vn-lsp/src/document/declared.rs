use std::sync::Arc;

use vn_core::{TokenKind, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::rehome::{rehome_ty, rehome_ty_with_origin};
use vn_sem::resolver::ImportResolver;
use vn_sem::semantic_info::ResolvedMemberKind;
use vn_sem::symbol::{Symbol, SymbolId, SymbolKind};
use vn_sem::types::{ClassMemberInfo, Type};

use super::{DocumentState, SymbolTarget, SymbolView, TokenRecord};

pub struct Declared {
    home: Option<Arc<BindResult>>,
    id: SymbolId,
    ty: Type,
    scope: Option<Arc<str>>,
    offset: u32,
}

struct Scope {
    name: String,
    origin: Option<String>,
}

impl Declared {
    fn bind<'a>(&'a self, state: &'a DocumentState) -> &'a BindResult {
        self.home.as_deref().unwrap_or(&state.db.bind)
    }

    pub fn symbol<'a>(&'a self, state: &'a DocumentState) -> &'a Symbol {
        self.bind(state).arena.get(self.id)
    }

    pub fn view<'a>(&'a self, state: &'a DocumentState) -> SymbolView<'a> {
        SymbolView {
            id: self.id,
            sym: self.symbol(state),
            ty: &self.ty,
            db: &state.db,
            interner: &self.bind(state).interner,
            home: self.home.as_deref().map(|home| home.source_file.as_ref()),
        }
    }

    pub fn offset(&self) -> u32 {
        self.offset
    }

    pub fn module(&self) -> Option<&str> {
        self.home.as_deref().map(|home| home.source_file.as_ref())
    }

    pub fn scope(&self) -> Option<&str> {
        self.scope.as_deref()
    }

    pub fn payload(&self, state: &DocumentState) -> Option<Vec<(Arc<str>, Type)>> {
        let bind = self.bind(state);
        let name = bind.interner.resolve(self.symbol(state).name);
        let fields = bind.variant_fields(self.scope()?, name)?;
        Some(
            fields
                .iter()
                .map(|(field, ty)| (field.clone(), state.at_home(*ty, self.home.as_deref())))
                .collect(),
        )
    }

    pub fn written_tag(&self, state: &DocumentState) -> Option<i64> {
        let bind = self.bind(state);
        let owner = self.scope()?;
        let tags = bind.enum_variant_tags.get(owner)?;
        let counted = tags.iter().copied().eq(0..tags.len() as i64);
        let name = bind.interner.resolve(self.symbol(state).name);
        let at = bind
            .sum_type_variants
            .get(owner)?
            .iter()
            .position(|variant| variant.as_ref() == name)?;
        tags.get(at).copied().filter(|_| !counted)
    }

    pub fn typed(self, ty: Type) -> Self {
        Self { ty, ..self }
    }

    pub fn target(&self, state: &DocumentState) -> SymbolTarget {
        let name = self
            .bind(state)
            .interner
            .resolve(self.symbol(state).name)
            .to_owned();
        match self.scope() {
            Some(owner) => SymbolTarget::Member {
                parent_name: owner.to_owned(),
                member_name: name,
            },
            None => SymbolTarget::Global {
                origin: super::module_uri(self.module().unwrap_or(&state.uri)),
                canonical_name: name,
            },
        }
    }
}

impl DocumentState {
    pub fn matches_a_variant(&self, symbol: SymbolView<'_>) -> bool {
        symbol.kind() == SymbolKind::Let
            && self
                .db
                .member_resolutions
                .get(&symbol.sym.offset)
                .is_some_and(|found| found.member_kind == ResolvedMemberKind::EnumMember)
    }

    pub fn declaration_at(&self, tok: &TokenRecord) -> Option<Declared> {
        if let Some(found) = self.db.member_resolutions.get(&tok.offset) {
            let declared = self.declared_in(&found.receiver_ty, &found.member_name)?;
            let holds_a_value = matches!(
                declared.symbol(self).kind,
                SymbolKind::Var
                    | SymbolKind::Let
                    | SymbolKind::Const
                    | SymbolKind::Function
                    | SymbolKind::Method
                    | SymbolKind::Property
            );
            return Some(if holds_a_value {
                declared.typed(found.member_ty)
            } else {
                declared
            });
        }
        let index = self
            .tokens
            .binary_search_by_key(&tok.offset, |token| token.offset)
            .ok()?;
        if let Some(module) = self.imports_name_from(index) {
            return self.exported(&module, self.lexeme(tok));
        }
        if let Some(before) = index.checked_sub(2)
            && self.tokens[index - 1].kind == TokenKind::Dot
        {
            let scope = self.scope_named_at(&self.tokens[before])?;
            return self.declared_in(&scope, self.lexeme(tok));
        }
        self.variant_declared_at(tok)
    }

    pub fn in_specifier_list(&self, index: usize) -> bool {
        let tokens = &self.tokens;
        for j in (0..index).rev() {
            let kind = tokens[j].kind;
            if matches!(
                kind,
                TokenKind::Identifier | TokenKind::Comma | TokenKind::As | TokenKind::Type
            ) {
                continue;
            }
            if kind != TokenKind::LBrace {
                return false;
            }
            let kind_before = |back: usize| {
                j.checked_sub(back)
                    .and_then(|k| tokens.get(k))
                    .map(|t| t.kind)
            };
            let before = match kind_before(1) {
                Some(TokenKind::Type) => kind_before(2),
                other => other,
            };
            return matches!(before, Some(TokenKind::Import | TokenKind::Export));
        }
        false
    }

    fn imports_name_from(&self, index: usize) -> Option<String> {
        let tokens = &self.tokens;
        let renames = index
            .checked_sub(1)
            .is_some_and(|before| tokens[before].kind == TokenKind::As);
        if renames || !self.in_specifier_list(index) {
            return None;
        }
        let close = tokens[index..]
            .iter()
            .position(|t| t.kind == TokenKind::RBrace)?
            + index;
        tokens
            .get(close + 1)
            .filter(|t| t.kind == TokenKind::From)?;
        let literal = tokens.get(close + 2).filter(|t| t.kind == TokenKind::Str)?;
        let specifier = self.lexeme(literal).trim_matches(['"', '\'']);
        if self.resolver.library().is_known_module(specifier) {
            return Some(specifier.to_owned());
        }
        let path = super::uri_to_path(&self.uri);
        let base = std::path::Path::new(&path).parent()?;
        self.resolver.resolve_specifier(base, specifier)
    }

    pub fn scope_named_at(&self, tok: &TokenRecord) -> Option<Type> {
        let (kind, ty) = match self.declaration_at(tok) {
            Some(declared) => (declared.symbol(self).kind, declared.ty),
            None => {
                let (id, ty) = self.db.resolve_at(self.lexeme(tok), tok.offset)?;
                (self.db.bind.arena.get(id).kind, ty)
            }
        };
        matches!(kind, SymbolKind::Namespace | SymbolKind::Enum).then_some(ty)
    }

    fn variant_declared_at(&self, tok: &TokenRecord) -> Option<Declared> {
        let name = self.lexeme(tok);
        if !self.db.bind.sum_variant_parent.contains_key(name) {
            return None;
        }
        self.db
            .bind
            .type_members
            .enums
            .iter()
            .find_map(|(owner, members)| {
                let member = members
                    .iter()
                    .find(|m| m.offset == tok.offset && m.name.as_ref() == name)?;
                self.scoped(None, owner, member)
            })
    }

    pub fn declared_in(&self, scope: &Type, name: &str) -> Option<Declared> {
        let Scope {
            name: owner,
            origin,
        } = self.scope_of(scope)?;
        if owner == vn_core::well_known::WILDCARD_MODULE {
            return self.exported(origin.as_deref()?, name);
        }
        let home = self.home_of(origin.as_deref());
        let bind = home.as_deref().unwrap_or(&self.db.bind);
        let nested = bind
            .type_members
            .namespaces
            .get(owner.as_str())
            .and_then(|members| members.iter().find(|m| m.name.as_ref() == name));
        let variant = || {
            bind.variant_fields(&owner, name)?;
            bind.type_members
                .enums
                .get(owner.as_str())?
                .iter()
                .find(|m| m.name.as_ref() == name)
        };
        let member = nested.or_else(variant)?;
        self.scoped(home.clone(), &owner, member)
    }

    pub fn member_declared_at(&self, receiver: &Type, name: &str) -> Option<(Option<String>, u32)> {
        let described = {
            let types = self.db.types.borrow();
            (receiver.builtin_of(&types) == Some(vn_core::BuiltinType::Class))
                .then(|| receiver.builtin_arg(0, &types))
        };
        if let Some(found) = described.and_then(|class| self.member_declared_at(&class, name)) {
            return Some(found);
        }
        let mut seen = std::collections::BTreeSet::new();
        let (owner, origin) = self.receiver_scope(receiver)?;
        let mut pending = vec![Scope {
            name: owner,
            origin,
        }];
        while let Some(owner) = pending.pop() {
            if !seen.insert((owner.name.clone(), owner.origin.clone())) {
                continue;
            }
            let home = self.home_of(owner.origin.as_deref());
            let bind = home.as_deref().unwrap_or(&self.db.bind);
            let held = &bind.type_members;
            let members = held
                .classes
                .get(owner.name.as_str())
                .map(|class| &class.members)
                .into_iter()
                .chain(held.interfaces.get(owner.name.as_str()))
                .chain(held.enums.get(owner.name.as_str()))
                .flatten();
            if let Some(member) = members
                .filter(|m| m.offset > 0)
                .find(|m| m.name.as_ref() == name)
            {
                let module = home.as_deref().map(|home| home.source_file.to_string());
                return Some((module, member.offset));
            }
            let view = vn_sem::bind::BindView::new(bind, self.resolver.as_ref());
            pending.extend(view.heritage(&owner.name, None).into_iter().map(|parent| {
                Scope {
                    name: parent.name.to_string(),
                    origin: Some(
                        parent
                            .origin
                            .unwrap_or(bind.source_file.clone())
                            .to_string(),
                    ),
                }
            }));
        }
        None
    }

    pub fn members_declared_in(&self, scope: &Type) -> Vec<Declared> {
        let Some(Scope { name, origin }) = self.scope_of(scope) else {
            return Vec::new();
        };
        if name == vn_core::well_known::WILDCARD_MODULE {
            let Some(module) = origin else {
                return Vec::new();
            };
            let exports = self.resolver.exports_of(&module);
            return exports
                .written_names()
                .into_iter()
                .filter_map(|exported| self.exported(&module, exported))
                .collect();
        }
        let home = self.home_of(origin.as_deref());
        let held = &home.as_deref().unwrap_or(&self.db.bind).type_members;
        held.namespaces
            .get(name.as_str())
            .into_iter()
            .chain(held.enums.get(name.as_str()))
            .flatten()
            .filter_map(|member| self.declared_in(scope, &member.name))
            .collect()
    }

    pub fn exported(&self, module: &str, name: &str) -> Option<Declared> {
        let exports = self.resolver.exports_of(module);
        let symbol = exports.get(name)?;
        let declaring = symbol
            .origin_module
            .and_then(|origin| exports.table.name(origin))
            .unwrap_or(module);
        let home = vn_sem::resolve::module_named(declaring, self.resolver.as_ref())?;
        let declared_name = symbol.original_name.unwrap_or(symbol.name);
        let id = home.arena.all().iter().position(|candidate| {
            candidate.offset == symbol.offset
                && candidate.kind == symbol.kind
                && candidate.name == declared_name
        })?;
        let ty = symbol
            .ty
            .map(|ty| rehome_ty(ty, &exports.table, &mut self.db.types_mut()))
            .unwrap_or_default();
        Some(Declared {
            home: Some(home),
            id,
            ty,
            scope: None,
            offset: symbol.offset,
        })
    }

    fn scoped(
        &self,
        home: Option<Arc<BindResult>>,
        owner: &str,
        member: &ClassMemberInfo,
    ) -> Option<Declared> {
        let id = member.symbol_id?;
        let bind = home.as_deref().unwrap_or(&self.db.bind);
        let symbol = bind.arena.get(id);
        let settled = home
            .is_none()
            .then(|| self.db.symbol_types.get(&id).copied())
            .flatten();
        let ty = settled.or(symbol.ty).unwrap_or(member.ty);
        let ty = self.at_home(ty, home.as_deref());
        Some(Declared {
            id,
            ty,
            scope: Some(Arc::from(owner)),
            offset: member.offset,
            home,
        })
    }

    fn at_home(&self, ty: Type, home: Option<&BindResult>) -> Type {
        match home {
            Some(home) => rehome_ty_with_origin(ty, home, &mut self.db.types_mut()),
            None => ty,
        }
    }

    pub fn home_of(&self, origin: Option<&str>) -> Option<Arc<BindResult>> {
        origin
            .filter(|origin| *origin != self.db.bind.source_file.as_ref())
            .and_then(|origin| vn_sem::resolve::module_named(origin, self.resolver.as_ref()))
    }

    pub fn receiver_scope(&self, ty: &Type) -> Option<(String, Option<String>)> {
        let builtin = ty.builtin_of(&self.db.types.borrow());
        if let Some(builtin) = builtin {
            let module = builtin.core_module().to_owned();
            return Some((builtin.name().to_owned(), Some(module)));
        }
        let primitive = match self.db.ty_kind(ty) {
            TypeKind::Primitive(primitive) => Some(primitive),
            TypeKind::Literal(literal) => Some(literal.base()),
            TypeKind::Named(..)
            | TypeKind::Generic(..)
            | TypeKind::Unique(..)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => None,
        };
        match primitive {
            Some(primitive) => {
                let module = primitive.core_module()?.to_owned();
                Some((primitive.name().to_owned(), Some(module)))
            }
            None => self.db.nominal(ty),
        }
    }

    fn scope_of(&self, ty: &Type) -> Option<Scope> {
        let (name, origin) = self.db.nominal(ty)?;
        Some(Scope { name, origin })
    }

    pub fn is_struct(&self, view: SymbolView<'_>) -> bool {
        if view.kind() != SymbolKind::Class {
            return false;
        }
        let origin = self.db.nominal(view.ty()).and_then(|(_, origin)| origin);
        let home = self.home_of(view.home.or(origin.as_deref()));
        let bind = home.as_deref().unwrap_or(&self.db.bind);
        vn_sem::types::is_struct(
            view.ty(),
            &mut self.db.types_mut(),
            bind,
            self.resolver.as_ref(),
        )
    }

    pub fn is_whole_module(&self, ty: &Type) -> bool {
        self.db
            .nominal(ty)
            .is_some_and(|(name, _)| name == vn_core::well_known::WILDCARD_MODULE)
    }

    pub fn alias_body(&self, view: SymbolView<'_>) -> Option<Type> {
        let node = view.sym.alias_node.as_deref()?;
        let home = self.home_of(view.home);
        let bind = home.as_deref().unwrap_or(&self.db.bind);
        let scope =
            vn_sem::bind::BindView::new(bind, self.resolver.as_ref()).at(view.sym.alias_scope);
        Some(vn_sem::resolve::resolve_type_node(
            node,
            Some(&scope),
            &mut self.db.types_mut(),
        ))
    }
}

impl super::SemanticDB {
    pub fn types_mut(&self) -> std::cell::RefMut<'_, vn_sem::types::CheckerTyTable> {
        std::cell::RefMut::map(self.types.borrow_mut(), Arc::make_mut)
    }

    pub fn nominal(&self, ty: &Type) -> Option<(String, Option<String>)> {
        let types = self.types.borrow();
        let (name, origin) = match ty.kind(&types) {
            TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin) => (name, origin),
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
            | TypeKind::TypePredicate { .. } => return None,
        };
        let text = |atom| {
            types
                .name(atom)
                .or_else(|| self.bind.interner.try_resolve(atom))
                .map(str::to_owned)
        };
        Some((text(name)?, origin.and_then(text)))
    }
}
