use super::*;

impl<'m> Describer<'m> {
    pub(super) fn of(&mut self, id: TyId) -> Result<TypeDesc> {
        if self.tir.types.contains(id) {
            self.at(self.tir.types.get(id))
        } else {
            Ok(TypeDesc::Any)
        }
    }

    pub(super) fn handle(&mut self, kind: RuntimeKind, element: vn_tir::TyId) -> Result<TypeDesc> {
        if self.is_opaque(element) {
            return Ok(TypeDesc::Kind(kind));
        }
        let element = self.of(element)?;
        if element.is_any() {
            return Ok(TypeDesc::Kind(kind));
        }
        Ok(TypeDesc::Handle {
            kind,
            element: Box::new(element),
        })
    }

    pub(super) fn callable(&mut self, sig: vn_tir::SigId) -> Result<TypeDesc> {
        let Some(signature) = self.tir.types.signature(sig).cloned() else {
            return Ok(TypeDesc::Kind(RuntimeKind::Function));
        };
        let mut fixed = Vec::with_capacity(signature.params.len());
        for param in &signature.params {
            fixed.push(self.at(*param)?);
        }
        let rest = match (signature.has_rest, signature.params.last()) {
            (true, Some(BackendTy::Array(el, _))) => {
                fixed.pop();
                Some(Box::new(self.of(*el)?))
            }
            (true, Some(_)) => {
                fixed.pop();
                None
            }
            (true, None) | (false, _) => None,
        };
        let ret = self.at(signature.return_ty)?;
        Ok(TypeDesc::Callable {
            params: Box::new(TypeDesc::Args { fixed, rest }),
            ret: Box::new(ret),
        })
    }

    pub(super) fn is_null(&self, ty: BackendTy) -> bool {
        matches!(ty, BackendTy::Nullable(inner)
            if self.tir.types.contains(inner) && self.tir.types.get(inner) == BackendTy::Never)
    }

    pub(super) fn union(&mut self, id: UnionId) -> Result<TypeDesc> {
        if !self.tir.types.contains_union(id) {
            return Ok(TypeDesc::Any);
        }
        if let Some(at) = self
            .open
            .iter()
            .rposition(|open| *open == OpenScope::Union(id))
        {
            let name = self
                .tir
                .types
                .union_name(id)
                .map_or_else(|| "union".to_owned(), |name| name.to_string());
            return Ok(TypeDesc::Enclosing {
                up: (self.open.len() - 1 - at) as u32,
                name,
            });
        }
        self.open.push(OpenScope::Union(id));
        let members = self.tir.types.get_union(id).to_vec();
        let mut alternatives = Vec::with_capacity(members.len());
        for member in members {
            let desc = if self.is_null(member) {
                TypeDesc::Null
            } else {
                self.at(member)?
            };
            alternatives.push(desc);
        }
        self.open.pop();
        Ok(
            if let Some(top) = alternatives.iter().find(|a| a.is_any()) {
                top.clone()
            } else {
                TypeDesc::Union(alternatives)
            },
        )
    }

    pub(super) fn is_opaque(&self, id: vn_tir::TyId) -> bool {
        self.tir.types.contains(id)
            && self.tir.types.get(id) == BackendTy::Dynamic(DynReason::Opaque)
    }

    pub(super) fn at(&mut self, ty: BackendTy) -> Result<TypeDesc> {
        Ok(match ty {
            BackendTy::Unique(id, base) => {
                let name = self
                    .tir
                    .types
                    .unique_name(id)
                    .ok_or_else(|| {
                        OptError::Internal(format!("from_tir: missing unique {}", id.0))
                    })?
                    .to_owned();
                let name = if name.contains("::") {
                    name
                } else {
                    format!("{}::{}", self.tir.source_file.replace('\\', "/"), name)
                };
                TypeDesc::Unique {
                    name,
                    base: Box::new(self.at(base.representation())?),
                }
            }
            BackendTy::Literal(value) => TypeDesc::Literal(match value {
                vn_core::TypeLiteral::Int(n) => vn_core::TypeLiteral::Int(n),
                vn_core::TypeLiteral::Bool(b) => vn_core::TypeLiteral::Bool(b),
                vn_core::TypeLiteral::Char(c) => vn_core::TypeLiteral::Char(c),
                vn_core::TypeLiteral::Str(id) => vn_core::TypeLiteral::Str(
                    self.tir
                        .types
                        .literal_str(id)
                        .ok_or_else(|| {
                            OptError::Internal(format!("from_tir: missing literal string {}", id.0))
                        })?
                        .to_owned(),
                ),
            }),
            BackendTy::Num(kind) => TypeDesc::Num(kind),
            BackendTy::Bool => TypeDesc::Bool,
            BackendTy::Char => TypeDesc::Char,
            BackendTy::Str => TypeDesc::Str,
            BackendTy::Bytes => TypeDesc::Bytes,
            BackendTy::Decimal => TypeDesc::Decimal,
            BackendTy::BigInt => TypeDesc::BigInt,
            BackendTy::Array(el, _) if self.is_opaque(el) => TypeDesc::Kind(RuntimeKind::Array),
            BackendTy::Map(k, v) if self.is_opaque(k) || self.is_opaque(v) => {
                TypeDesc::Kind(RuntimeKind::Map)
            }
            BackendTy::Set(el) if self.is_opaque(el) => TypeDesc::Kind(RuntimeKind::Set),
            BackendTy::Array(el, _) => TypeDesc::Array(Box::new(self.of(el)?)),
            BackendTy::Map(k, v) => {
                let key = self.of(k)?;
                let val = self.of(v)?;
                TypeDesc::Map(Box::new(key), Box::new(val))
            }
            BackendTy::Set(el) => TypeDesc::Set(Box::new(self.of(el)?)),
            BackendTy::Range(el) => self.handle(RuntimeKind::Range, el)?,
            BackendTy::Task(el) => self.handle(RuntimeKind::Task, el)?,
            BackendTy::GeneratorCursor(el) => self.handle(RuntimeKind::GeneratorCursor, el)?,
            BackendTy::AsyncGeneratorCursor(el) => {
                self.handle(RuntimeKind::AsyncGeneratorCursor, el)?
            }
            BackendTy::ClassObject(_) => TypeDesc::Kind(RuntimeKind::Class),
            BackendTy::TaskHandle(el) => self.handle(RuntimeKind::TaskHandle, el)?,
            BackendTy::Tuple(list) => {
                if !self.tir.types.contains_list(list) {
                    return Ok(TypeDesc::Any);
                }
                let els = self.tir.types.get_list(list).to_vec();
                TypeDesc::Tuple(
                    els.into_iter()
                        .map(|el| self.at(el))
                        .collect::<Result<_>>()?,
                )
            }
            BackendTy::Class(class, args) => match self.tir.class(class) {
                Some(info) => {
                    let name = info.name.clone();
                    let described = self.arguments(args)?;
                    let scope = OpenScope::Class(class, described.clone());
                    if let Some(at) = self.open.iter().rposition(|open| *open == scope) {
                        return Ok(TypeDesc::Enclosing {
                            up: (self.open.len() - 1 - at) as u32,
                            name: name.to_string(),
                        });
                    }
                    let expands = !self
                        .open
                        .iter()
                        .any(|open| matches!(open, OpenScope::Class(other, _) if *other == class));
                    let members: Vec<(Arc<str>, BackendTy)> = if expands {
                        info.fields
                            .iter()
                            .filter(|field| info.is_public_field(&field.name))
                            .map(|field| (field.name.clone(), field.ty))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let class_ref = self.home(
                        self.tir
                            .class_origins
                            .get(class.0 as usize)
                            .and_then(Option::as_ref),
                    );
                    let level = self.level_of(&name);
                    let bound = self.bind_chain(class, &described)?;
                    self.open.push(scope);
                    let fields = members
                        .into_iter()
                        .map(|(field, ty)| {
                            Ok(FieldDesc {
                                name: field.to_string(),
                                ty: self.at(ty)?,
                                optional: false,
                                readonly: false,
                            })
                        })
                        .collect::<Result<_>>()?;
                    self.open.pop();
                    let first = self.substitutions.len() - bound;
                    let chain: Vec<(Arc<str>, Vec<TypeDesc>)> = self.substitutions[first..]
                        .iter()
                        .filter(|(of, _)| *of != name)
                        .cloned()
                        .collect();
                    let heritage = chain
                        .into_iter()
                        .map(|(of, args)| Binding {
                            owner: self.level_of(&of),
                            args,
                        })
                        .collect();
                    self.substitutions.truncate(first);
                    TypeDesc::Class {
                        class: class_ref,
                        name: name.to_string(),
                        level,
                        args: described,
                        heritage,
                        fields,
                    }
                }
                None => TypeDesc::Any,
            },
            BackendTy::Enum(id, args) => match self.tir.enum_info(id) {
                Some(info) => {
                    let name = info.name.clone();
                    let described = self.arguments(args)?;
                    TypeDesc::Enum {
                        class: self.home(info.origin.as_ref()),
                        name: name.to_string(),
                        plain: self.tir.types.is_plain_enum(id),
                        args: described,
                    }
                }
                None => TypeDesc::Any,
            },
            BackendTy::Fn(sig) => self.callable(sig)?,
            BackendTy::Nullable(inner) => {
                let inner = self.of(inner)?;
                if inner.is_any() {
                    inner
                } else {
                    TypeDesc::Nullable(Box::new(inner))
                }
            }
            BackendTy::Dynamic(DynReason::Interface(id)) => {
                match (
                    self.tir.types.shape_interface(id),
                    self.tir.types.shape_name(id),
                ) {
                    (Some(key), Some(name)) => TypeDesc::Interface {
                        key: key.to_string(),
                        name: name.to_string(),
                    },
                    (None, _) | (_, None) => {
                        return Err(OptError::Internal(
                            "an interface type reached run time without an identity".to_owned(),
                        ))
                    }
                }
            }
            BackendTy::Record(id) => {
                if !self.tir.types.contains_shape(id) {
                    return Ok(TypeDesc::Any);
                }
                if let Some(at) = self
                    .open
                    .iter()
                    .rposition(|open| *open == OpenScope::Shape(id))
                {
                    let name = match self.tir.types.shape_name(id) {
                        Some(name) => name.to_string(),
                        None => return Ok(TypeDesc::Any),
                    };
                    return Ok(TypeDesc::Enclosing {
                        up: (self.open.len() - 1 - at) as u32,
                        name,
                    });
                }
                self.open.push(OpenScope::Shape(id));
                let shape = self.tir.types.get_shape(id).to_vec();
                let fields = shape
                    .into_iter()
                    .map(|field| {
                        Ok(FieldDesc {
                            name: field.name.to_string(),
                            ty: self.at(field.ty)?,
                            optional: field.optional,
                            readonly: field.readonly,
                        })
                    })
                    .collect::<Result<_>>()?;
                self.open.pop();
                TypeDesc::Object(fields)
            }
            BackendTy::Dynamic(DynReason::Union(id)) => self.union(id)?,
            BackendTy::Dynamic(DynReason::Declared) => TypeDesc::Any,
            BackendTy::Dynamic(DynReason::Param(id)) => self.param(id),
            BackendTy::Dynamic(DynReason::Generic) => TypeDesc::unclaimed(0, "?"),
            BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(
                DynReason::HostBoundary
                | DynReason::IndexSignature
                | DynReason::CoreMember
                | DynReason::Spread
                | DynReason::Opaque
                | DynReason::Boxed
                | DynReason::Runtime,
            ) => TypeDesc::Any,
        })
    }
}
