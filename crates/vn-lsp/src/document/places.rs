use std::borrow::Cow;
use std::collections::{BTreeSet, VecDeque};

use vn_core::{TokenKind, TypeKind};
use vn_sem::symbol::{SymbolId, SymbolKind};
use vn_sem::types::Type;

use super::written::{Form, Shape, Written};
use super::{Declared, DocumentState, TokenRecord};
use vn_pipeline::Session;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub uri: String,
    pub line: u32,
    pub col: u32,
}

fn opens(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket
    )
}

fn closes(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket
    )
}

struct Found {
    module: Option<String>,
    offset: u32,
}

struct Listing<'a> {
    uri: String,
    text: Cow<'a, str>,
    tokens: Cow<'a, [TokenRecord]>,
}

impl Listing<'_> {
    fn lexeme(&self, token: &TokenRecord) -> &str {
        super::token_lexeme(&self.text, token)
    }

    fn first_named(&self, offset: u32, name: &str) -> Option<Place> {
        let first = self.tokens.partition_point(|t| t.offset < offset);
        self.tokens[first..]
            .iter()
            .find(|t| self.lexeme(t) == name)
            .map(|t| self.place(t))
    }

    fn field_named(&self, offset: u32, name: &str) -> Option<Place> {
        let first = self.tokens.partition_point(|t| t.offset < offset);
        let mut depth = 0usize;
        for (at, token) in self.tokens.iter().enumerate().skip(first) {
            if opens(token.kind) {
                depth += 1;
            } else if closes(token.kind) {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return None;
                }
            } else if depth == 1 && self.lexeme(token) == name {
                let labels = |ahead: usize| {
                    self.tokens
                        .get(at + ahead)
                        .is_some_and(|next| next.kind == TokenKind::Colon)
                };
                if labels(1) || labels(2) {
                    return Some(self.place(token));
                }
            }
        }
        None
    }

    fn place(&self, token: &TokenRecord) -> Place {
        Place {
            uri: self.uri.clone(),
            line: token.line,
            col: token.col,
        }
    }
}

impl DocumentState {
    pub fn places_at(&self, session: &Session, line: u32, col: u32) -> Vec<Place> {
        let Some(token) = self.identifier_token_at(line, col) else {
            return Vec::new();
        };
        let Ok(index) = self
            .tokens
            .binary_search_by_key(&token.offset, |t| t.offset)
        else {
            return Vec::new();
        };
        let written = self.written();
        let declares = written.names.contains(&token.offset);
        let labels = written.keys.contains(&token.offset);
        let written_as_name = self
            .ast
            .as_ref()
            .is_some_and(|ast| ast.name_tokens.binary_search(&token.offset).is_ok());
        if token.kind != TokenKind::Identifier && !written_as_name && !declares && !labels {
            return Vec::new();
        }
        if declares {
            let own = self.listing(None);
            return own.map(|own| own.place(token)).into_iter().collect();
        }
        if let Some(place) = self.named_place(token) {
            return vec![place];
        }
        if let Some(field) = self.db.member_resolutions.get(&token.offset) {
            return self.shape_places(session, &field.receiver_ty, &field.member_name);
        }
        if labels {
            let own = self.listing(None);
            return own.map(|own| own.place(token)).into_iter().collect();
        }
        if let Some(place) = self.labelled_place(index) {
            return vec![place];
        }
        self.symbol_place(token).into_iter().collect()
    }

    pub fn type_places_at(&self, session: &Session, line: u32, col: u32) -> Vec<Place> {
        let Some(token) = self.identifier_token_at(line, col) else {
            return Vec::new();
        };
        let payload = self
            .tokens
            .binary_search_by_key(&token.offset, |t| t.offset)
            .ok()
            .and_then(|index| self.payload_field_at(index));
        let ty = match self.declaration_at(token) {
            Some(declared) => Some(*declared.view(self).ty()),
            None if payload.is_some() => payload.map(|(_, ty)| ty),
            None => match self.db.member_resolutions.get(&token.offset) {
                Some(member) => Some(member.member_ty),
                None => match self.checker_symbol_id_at_token(token) {
                    Some(id) => Some(*self.symbol(id).ty()),
                    None => self.db.expr_types.get(&token.offset).map(|info| info.ty),
                },
            },
        };
        let mut places = Vec::new();
        if let Some(ty) = ty {
            self.collect_type_places(session, &ty, &mut places);
        }
        places
    }

    fn collect_type_places(&self, session: &Session, ty: &Type, places: &mut Vec<Place>) {
        let mut found = match self.db.ty_kind(ty) {
            TypeKind::Array(element) => {
                return self.collect_type_places(session, &Type::resolved(element), places);
            }
            TypeKind::Union(list) => {
                for member in self.db.ty_list(list) {
                    self.collect_type_places(session, &member, places);
                }
                return;
            }
            TypeKind::Fn(_) => {
                let Some(shape) = self.db.fn_shape(ty) else {
                    return;
                };
                return self.collect_type_places(
                    session,
                    &Type::resolved(shape.return_type),
                    places,
                );
            }
            TypeKind::Record(_) | TypeKind::Interface(_) => self.record_places(session, ty),
            TypeKind::Named(..) | TypeKind::Generic(..) | TypeKind::Primitive(_) => {
                self.nominal_place(ty).into_iter().collect()
            }
            TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Tuple(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => Vec::new(),
        };
        found.retain(|place| !places.contains(place));
        places.append(&mut found);
    }

    fn nominal_place(&self, ty: &Type) -> Option<Place> {
        let (name, origin) = self.receiver_scope(ty)?;
        let home = self.home_of(origin.as_deref());
        let bind = home.as_deref().unwrap_or(&self.db.bind);
        let symbol = bind.arena.get(bind.type_symbol(&name)?);
        self.listing(home.as_deref().map(|home| home.source_file.as_ref()))?
            .first_named(symbol.offset, bind.interner.resolve(symbol.name))
    }

    fn named_place(&self, token: &TokenRecord) -> Option<Place> {
        if let Some(declared) = self.declaration_at(token) {
            let listing = self.listing(declared.module())?;
            return listing.first_named(declared.offset(), declared.view(self).name());
        }
        let member = self.db.member_resolutions.get(&token.offset)?;
        let name = member.member_name.as_ref();
        let desugar = &self.db.desugar;
        let extension = [
            &desugar.extension_calls,
            &desugar.extension_members,
            &desugar.extension_bound,
            &desugar.extension_set_members,
        ]
        .into_iter()
        .find_map(|bound| bound.get(&token.offset));
        let found = match extension {
            Some(mangled) => self.extension_declared_as(mangled)?,
            None => {
                let (module, offset) = self.member_declared_at(&member.receiver_ty, name)?;
                Found { module, offset }
            }
        };
        self.listing(found.module.as_deref())?
            .first_named(found.offset, name)
    }

    fn extension_declared_as(&self, mangled: &str) -> Option<Found> {
        let bind = &self.db.bind;
        let atom = bind.interner.get(mangled)?;
        let id = bind
            .scopes
            .get(bind.global_scope)
            .resolve(atom, &bind.scopes)?;
        let symbol = bind.arena.get(id);
        Some(Found {
            module: symbol
                .origin_module
                .map(|origin| self.name(origin).to_owned()),
            offset: symbol.offset,
        })
    }

    fn symbol_place(&self, token: &TokenRecord) -> Option<Place> {
        let id = self.checker_symbol_id_at_token(token)?;
        if id >= self.db.bind.arena.len() {
            return None;
        }
        let symbol = self.db.bind.arena.get(id);
        let module = symbol.origin_module.map(|origin| self.name(origin));
        if module.is_some() && symbol.ty.is_some_and(|ty| self.is_whole_module(&ty)) {
            return Some(Place {
                uri: self.source_uri(module)?,
                line: 0,
                col: 0,
            });
        }
        let name = self.name(symbol.original_name.unwrap_or(symbol.name));
        self.listing(module)?.first_named(symbol.offset, name)
    }

    fn labelled_callee(&self, index: usize) -> Option<&TokenRecord> {
        let kind_at = |at: usize| self.tokens.get(at).map(|t| t.kind);
        if kind_at(index + 1) != Some(TokenKind::Colon)
            || !matches!(
                kind_at(index.checked_sub(1)?),
                Some(TokenKind::LParen | TokenKind::LBrace | TokenKind::Comma)
            )
        {
            return None;
        }
        let mut depth = 0usize;
        let opener = (0..index).rev().find(|&at| {
            let kind = self.tokens[at].kind;
            if closes(kind) {
                depth += 1;
            } else if opens(kind) {
                if depth == 0 {
                    return true;
                }
                depth -= 1;
            }
            false
        })?;
        let mut callee = opener.checked_sub(1)?;
        if self.tokens[callee].kind == TokenKind::RAngle {
            callee = (0..callee)
                .rev()
                .find(|&at| self.tokens[at].kind == TokenKind::LAngle)?
                .checked_sub(1)?;
        }
        let callee = self.tokens.get(callee)?;
        if callee.kind != TokenKind::Identifier {
            return None;
        }
        Some(callee)
    }

    pub fn payload_field_at(&self, index: usize) -> Option<(Declared, Type)> {
        let name = self.lexeme(self.tokens.get(index)?);
        let variant = self.declaration_at(self.labelled_callee(index)?)?;
        let payload = variant.payload(self)?;
        let (_, ty) = payload.iter().find(|(field, _)| field.as_ref() == name)?;
        Some((variant, *ty))
    }

    fn labelled_place(&self, index: usize) -> Option<Place> {
        let name = self.lexeme(&self.tokens[index]);
        let found = self.called_at(self.labelled_callee(index)?)?;
        self.listing(found.module.as_deref())?
            .field_named(found.offset, name)
    }

    fn called_at(&self, callee: &TokenRecord) -> Option<Found> {
        let (kind, ty, module, offset) = match self.declaration_at(callee) {
            Some(declared) => {
                let view = declared.view(self);
                let module = declared.module().map(str::to_owned);
                (view.kind(), *view.ty(), module, declared.offset())
            }
            None => {
                if let Some(member) = self.db.member_resolutions.get(&callee.offset) {
                    let (module, offset) =
                        self.member_declared_at(&member.receiver_ty, &member.member_name)?;
                    return Some(Found { module, offset });
                }
                let id: SymbolId = self.checker_symbol_id_at_token(callee)?;
                let symbol = self.symbol(id);
                let module = symbol.origin().map(str::to_owned);
                (symbol.kind(), *symbol.ty(), module, symbol.sym.offset)
            }
        };
        let constructor = (kind == SymbolKind::Class)
            .then(|| self.member_declared_at(&ty, TokenKind::Constructor.as_str()))
            .flatten();
        Some(match constructor {
            Some((module, offset)) => Found { module, offset },
            None => Found { module, offset },
        })
    }

    fn listing(&self, module: Option<&str>) -> Option<Listing<'_>> {
        let uri = self.source_uri(module)?;
        if module.is_none() {
            return Some(Listing {
                uri,
                text: Cow::Borrowed(&self.source),
                tokens: Cow::Borrowed(&self.tokens),
            });
        }
        let text = self.module_text(module?)?;
        let (tokens, ..) = vn_lexer::scan(&text, "");
        let tokens = tokens
            .iter()
            .map(|t| TokenRecord::written_in(&text, t))
            .collect();
        Some(Listing {
            uri,
            text: Cow::Owned(text),
            tokens: Cow::Owned(tokens),
        })
    }

    fn module_text(&self, module: &str) -> Option<String> {
        let id = vn_core::ModuleId::from_canonical_str(module);
        Some(self.resolver.load_source(&id)?.text.to_string())
    }

    pub fn source_uri(&self, module: Option<&str>) -> Option<String> {
        let Some(module) = module else {
            return Some(self.uri.clone());
        };
        if module.starts_with("file://") {
            return Some(module.to_owned());
        }
        if std::path::Path::new(module).is_absolute() {
            return Some(vn_modules::resolver::path_to_uri(module));
        }
        let library = vn_sem::resolver::ImportResolver::library(self.resolver.as_ref());
        let path = crate::workspace::std_sources::resolve_module_file(library, module)?;
        let path = vn_core::paths::portable_path(&path.to_string_lossy());
        Some(vn_modules::resolver::path_to_uri(&path))
    }

    fn shape_places(&self, session: &Session, receiver: &Type, field: &str) -> Vec<Place> {
        self.shapes_of(session, receiver, Some(field))
    }

    fn record_places(&self, session: &Session, receiver: &Type) -> Vec<Place> {
        self.shapes_of(session, receiver, None)
    }

    fn shapes_of(&self, session: &Session, receiver: &Type, field: Option<&str>) -> Vec<Place> {
        let receivers = match self.db.ty_kind(receiver) {
            TypeKind::Union(list) => self.db.ty_list(list),
            TypeKind::Record(_) | TypeKind::Interface(_) => vec![*receiver],
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Tuple(_)
            | TypeKind::Named(..)
            | TypeKind::Generic(..)
            | TypeKind::Fn(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => return Vec::new(),
        };
        let mut places = Vec::new();
        let own = self.written();
        let mut imported: Option<Vec<DocumentState>> = None;
        for receiver in receivers {
            let wanted = Wanted::new(self, &receiver, field);
            if wanted.names.is_empty() {
                if let Some(field) = field
                    && let Some((module, offset)) = self.member_declared_at(&receiver, field)
                    && let Some(listing) = self.listing(module.as_deref())
                {
                    places.extend(listing.first_named(offset, field));
                }
                continue;
            }
            let exact = wanted.among(&own, Match::Exact);
            if !exact.is_empty() {
                places.extend(exact);
                continue;
            }
            let modules =
                imported.get_or_insert_with(|| self.modules_writing(session, &wanted.names));
            let foreign: Vec<Written<'_>> = modules.iter().map(DocumentState::written).collect();
            let found = foreign
                .iter()
                .map(|module| wanted.among(module, Match::Exact))
                .chain(
                    std::iter::once(&own)
                        .chain(&foreign)
                        .map(|module| wanted.among(module, Match::Generic)),
                )
                .chain(std::iter::once_with(|| wanted.among(&own, Match::Literal)))
                .find(|found| !found.is_empty());
            places.extend(found.unwrap_or_default());
        }
        let mut seen = Vec::new();
        places.retain(|place| {
            let fresh = !seen.contains(place);
            if fresh {
                seen.push(place.clone());
            }
            fresh
        });
        places
    }

    fn modules_writing(&self, session: &Session, names: &[String]) -> Vec<DocumentState> {
        let mut seen = BTreeSet::new();
        let mut pending: VecDeque<String> =
            self.db.bind.deps.iter().map(ToString::to_string).collect();
        let core = vn_sem::resolver::ImportResolver::library(self.resolver.as_ref());
        pending.extend(core.core_module_ids().into_iter().map(str::to_owned));
        let mut found = Vec::new();
        while let Some(module) = pending.pop_front() {
            if !seen.insert(module.clone()) {
                continue;
            }
            let Some(home) = self.home_of(Some(&module)) else {
                continue;
            };
            pending.extend(home.deps.iter().map(ToString::to_string));
            let Some(uri) = self.source_uri(Some(&module)) else {
                continue;
            };
            let Some(source) = self.module_text(&module) else {
                continue;
            };
            if !names.iter().all(|name| source.contains(name.as_str())) {
                continue;
            }
            found.push(crate::pipeline::run_pipeline(
                source,
                uri,
                session,
                crate::pipeline::Depth::Checked,
                &Default::default(),
            ));
        }
        found
    }

    fn written_type(&self, shape: &Shape<'_>) -> Option<String> {
        match shape.form {
            Form::Literal(id) => self.db.expr_table.get(&id).map(|e| self.ty_text(&e.ty)),
            Form::Annotation(node) => {
                let scope = vn_sem::bind::BindView::new(&self.db.bind, self.resolver.as_ref())
                    .at(self.db.scope_at_offset(node.range.start.offset));
                let ty = vn_sem::resolve::resolve_type_node(
                    node,
                    Some(&scope),
                    &mut self.db.types_mut(),
                );
                Some(self.ty_text(&ty))
            }
        }
    }

    fn mentions_a_parameter(&self, range: vn_core::SourceRange) -> bool {
        let first = self
            .tokens
            .partition_point(|t| t.offset < range.start.offset);
        self.tokens[first..]
            .iter()
            .take_while(|t| t.offset < range.end.offset)
            .filter(|t| t.kind == TokenKind::Identifier)
            .filter_map(|t| self.db.resolve_at(self.lexeme(t), t.offset))
            .any(|(id, _)| self.db.bind.arena.get(id).kind == SymbolKind::TypeParameter)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Match {
    Exact,
    Generic,
    Literal,
}

struct Wanted<'a> {
    names: Vec<String>,
    text: String,
    field: Option<&'a str>,
}

impl<'a> Wanted<'a> {
    fn new(state: &DocumentState, receiver: &Type, field: Option<&'a str>) -> Self {
        let types = state.db.types.borrow();
        let mut names: Vec<String> = match receiver.kind(&types) {
            TypeKind::Record(members) | TypeKind::Interface(members) => types
                .get_object_members(members)
                .iter()
                .filter_map(|member| match member {
                    vn_sem::types::ObjectTypeMember::Property { name, .. }
                    | vn_sem::types::ObjectTypeMember::Method { name, .. } => {
                        Some(name.to_string())
                    }
                    vn_sem::types::ObjectTypeMember::Callable { .. } => None,
                })
                .collect(),
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Named(..)
            | TypeKind::Generic(..)
            | TypeKind::Fn(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => Vec::new(),
        };
        drop(types);
        names.sort();
        Self {
            names,
            text: state.ty_text(receiver),
            field,
        }
    }

    fn among(&self, written: &Written<'_>, how: Match) -> Vec<Place> {
        let state = written.state();
        written
            .shapes
            .iter()
            .filter(|shape| {
                let mut names: Vec<&str> = shape.fields.iter().map(|(n, _)| n.as_str()).collect();
                names.sort_unstable();
                names.iter().eq(self.names.iter())
            })
            .filter(|shape| match (how, &shape.form) {
                (Match::Exact, Form::Annotation(_)) | (Match::Literal, Form::Literal(_)) => {
                    state.written_type(shape).as_deref() == Some(self.text.as_str())
                }
                (Match::Generic, Form::Annotation(node)) => state.mentions_a_parameter(node.range),
                (Match::Exact | Match::Generic, Form::Literal(_))
                | (Match::Literal, Form::Annotation(_)) => false,
            })
            .filter_map(|shape| {
                let offset = match (self.field, &shape.form) {
                    (Some(field), _) => shape.fields.iter().find(|(n, _)| n == field)?.1,
                    (None, Form::Annotation(node)) => node.range.start.offset,
                    (None, Form::Literal(_)) => return None,
                };
                let at = state
                    .tokens
                    .binary_search_by_key(&offset, |t| t.offset)
                    .ok()?;
                Some(Place {
                    uri: state.uri.clone(),
                    line: state.tokens[at].line,
                    col: state.tokens[at].col,
                })
            })
            .collect()
    }
}
