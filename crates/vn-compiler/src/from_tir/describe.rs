use crate::OptError;
type Result<T> = std::result::Result<T, OptError>;
use std::sync::Arc;
use vn_core::type_desc::FieldDesc;
use vn_core::type_desc::FUNCTION_BINDING;
use vn_core::{RuntimeKind, TypeDesc};
use vn_tir::{
    BackendTy, DynReason, ParamId, ParamOwner, ShapeId, TirFunction, TirModule, TyId, UnionId,
};
use vn_types::chunk::{ContractWitness, ParamContract};

pub(crate) struct Describer<'m> {
    tir: &'m TirModule,
    pub witnesses: Vec<Arc<str>>,
    open: Vec<OpenScope>,
    receiver_class: Option<Arc<str>>,
    pub substitutions: Vec<(Arc<str>, Vec<TypeDesc>)>,
    pub uses_receiver: bool,
    pub function: Option<Arc<str>>,
    pub uses_type_args: bool,
}

#[derive(Clone, PartialEq)]
enum OpenScope {
    Shape(ShapeId),
    Union(UnionId),
    Class(vn_tir::ClassId, Vec<TypeDesc>),
}

impl<'m> Describer<'m> {
    pub(crate) fn new(tir: &'m TirModule) -> Self {
        Describer {
            tir,
            witnesses: Vec::new(),
            open: Vec::new(),
            receiver_class: None,
            substitutions: Vec::new(),
            uses_receiver: false,
            function: None,
            uses_type_args: false,
        }
    }

    pub(crate) fn within(tir: &'m TirModule, receiver_class: Option<Arc<str>>) -> Self {
        Describer {
            receiver_class,
            ..Describer::new(tir)
        }
    }

    pub(crate) fn level_of(&self, class: &Arc<str>) -> u32 {
        let mut parent = self
            .tir
            .classes
            .iter()
            .find(|info| info.name == *class)
            .and_then(|info| info.parent);
        let mut level = 0;
        while let Some(info) = parent.and_then(|id| self.tir.class(id))
            && (level as usize) < self.tir.classes.len()
        {
            level += 1;
            parent = info.parent;
        }
        level
    }

    fn own_param(&mut self, running: bool, index: u16, name: &str) -> TypeDesc {
        if !running {
            return TypeDesc::Erased;
        }
        self.uses_type_args = true;
        TypeDesc::Param {
            owner: FUNCTION_BINDING,
            index: u32::from(index),
            name: name.to_string(),
        }
    }

    fn param(&mut self, id: ParamId) -> TypeDesc {
        let Some(info) = self.tir.types.param(id) else {
            return TypeDesc::Erased;
        };
        let owner = match &info.owner {
            ParamOwner::Type(owner) => owner.clone(),
            ParamOwner::Function(function) => {
                let running = self.function.as_deref() == Some(function.as_ref());
                return self.own_param(running, info.index, &info.name);
            }
            ParamOwner::Member { of, name } => {
                let running = self
                    .function
                    .as_deref()
                    .and_then(|function| function.strip_prefix(of.as_ref()))
                    .and_then(|rest| rest.strip_prefix('.'))
                    == Some(name.as_ref());
                return self.own_param(running, info.index, &info.name);
            }
            ParamOwner::Closure(_) | ParamOwner::Extension(_) => return TypeDesc::Erased,
        };
        let (index, name) = (info.index, info.name.to_string());
        if let Some((_, args)) = self.substitutions.iter().rev().find(|(of, _)| *of == owner) {
            return args
                .get(usize::from(index))
                .cloned()
                .unwrap_or(TypeDesc::Erased);
        }
        if self.receiver_class.as_ref() != Some(&owner) {
            return TypeDesc::Erased;
        }
        self.uses_receiver = true;
        TypeDesc::Param {
            owner: self.level_of(&owner),
            index: u32::from(index),
            name,
        }
    }

    pub(crate) fn describe(&mut self, ty: BackendTy) -> Result<TypeDesc> {
        self.at(ty)
    }

    pub(crate) fn arguments(&mut self, args: vn_tir::TyListId) -> Result<Vec<TypeDesc>> {
        if !self.tir.types.contains_list(args) {
            return Ok(Vec::new());
        }
        self.tir
            .types
            .get_list(args)
            .to_vec()
            .into_iter()
            .map(|arg| self.at(arg))
            .collect()
    }

    pub(crate) fn bind_chain(
        &mut self,
        class: vn_tir::ClassId,
        described: &[TypeDesc],
    ) -> Result<usize> {
        let before = self.substitutions.len();
        let mut current = Some(class);
        let mut args: Vec<TypeDesc> = described.to_vec();
        let mut visited = 0;
        while let Some(id) = current
            && visited <= self.tir.classes.len()
            && let Some(info) = self.tir.class(id)
        {
            let parent_args = info.parent_args.clone();
            let parent = info.parent;
            let name = info.name.clone();
            if !args.is_empty() {
                self.substitutions.push((name, args));
            }
            args = parent_args
                .into_iter()
                .map(|arg| self.at(arg))
                .collect::<Result<_>>()?;
            current = parent;
            visited += 1;
        }
        Ok(self.substitutions.len() - before)
    }

    fn of(&mut self, id: TyId) -> Result<TypeDesc> {
        if self.tir.types.contains(id) {
            self.at(self.tir.types.get(id))
        } else {
            Ok(TypeDesc::Erased)
        }
    }

    fn witness(&mut self, name: &Arc<str>) -> u32 {
        match self.witnesses.iter().position(|w| w == name) {
            Some(at) => at as u32,
            None => {
                self.witnesses.push(name.clone());
                self.witnesses.len() as u32 - 1
            }
        }
    }

    fn is_null(&self, ty: BackendTy) -> bool {
        matches!(ty, BackendTy::Nullable(inner)
            if self.tir.types.contains(inner) && self.tir.types.get(inner) == BackendTy::Never)
    }

    fn union(&mut self, id: UnionId) -> Result<TypeDesc> {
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

    fn is_opaque(&self, id: vn_tir::TyId) -> bool {
        self.tir.types.contains(id)
            && self.tir.types.get(id) == BackendTy::Dynamic(DynReason::Opaque)
    }

    fn at(&mut self, ty: BackendTy) -> Result<TypeDesc> {
        Ok(match ty {
            BackendTy::Unique(id, base) => {
                let name = self
                    .tir
                    .types
                    .unique_name(id)
                    .ok_or_else(|| OptError::Internal(format!("from_tir: missing unique {}", id.0)))?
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
            BackendTy::Array(el) if self.is_opaque(el) => TypeDesc::Kind(RuntimeKind::Array),
            BackendTy::Map(k, v) if self.is_opaque(k) || self.is_opaque(v) => {
                TypeDesc::Kind(RuntimeKind::Map)
            }
            BackendTy::Set(el) if self.is_opaque(el) => TypeDesc::Kind(RuntimeKind::Set),
            BackendTy::Array(el) => TypeDesc::Array(Box::new(self.of(el)?)),
            BackendTy::Map(k, v) => {
                let key = self.of(k)?;
                let val = self.of(v)?;
                TypeDesc::Map(Box::new(key), Box::new(val))
            }
            BackendTy::Set(el) => TypeDesc::Set(Box::new(self.of(el)?)),
            BackendTy::Range(_) => TypeDesc::Kind(RuntimeKind::Range),
            BackendTy::Task(_) => TypeDesc::Kind(RuntimeKind::Task),
            BackendTy::Generator(_) => TypeDesc::Kind(RuntimeKind::Generator),
            BackendTy::AsyncGenerator(_) => TypeDesc::Kind(RuntimeKind::AsyncGenerator),
            BackendTy::ClassObject(_) => TypeDesc::Kind(RuntimeKind::Class),
            BackendTy::TaskHandle(_) => TypeDesc::Kind(RuntimeKind::TaskHandle),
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
                    let witness = self.witness(&name);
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
                    self.substitutions
                        .truncate(self.substitutions.len() - bound);
                    TypeDesc::Class {
                        witness,
                        name: name.to_string(),
                        level,
                        args: described,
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
                        witness: self.witness(&name),
                        name: name.to_string(),
                        args: described,
                    }
                }
                None => TypeDesc::Any,
            },
            BackendTy::Fn(_) => TypeDesc::Callable,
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
            BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(
                DynReason::HostBoundary
                | DynReason::IndexSignature
                | DynReason::CoreMember
                | DynReason::Spread
                | DynReason::Generic
                | DynReason::Opaque
                | DynReason::Boxed
                | DynReason::Runtime,
            ) => TypeDesc::Erased,
        })
    }
}

fn global_name(tir: &TirModule, bare: &str) -> ContractWitness {
    match tir.global_names.iter().position(|n| n.as_ref() == bare) {
        Some(slot) => ContractWitness::Slot(slot as u32),
        None => ContractWitness::Name(format!("{}::{}", tir.source_file.replace('\\', "/"), bare)),
    }
}

pub(crate) fn param_contract(tir: &TirModule, f: &TirFunction) -> Result<Option<ParamContract>> {
    let defaulted = super::build::defaulted_param_mask(&f.body, f.params.len());
    let mut describer = Describer::new(tir);
    let mut fixed: Vec<TypeDesc> = f
        .params
        .iter()
        .zip(&defaulted)
        .map(|(ty, defaulted)| {
            let desc = describer.describe(*ty)?;
            Ok(match desc {
                TypeDesc::Any
                | TypeDesc::Erased
                | TypeDesc::Param { .. }
                | TypeDesc::Instance(_)
                | TypeDesc::Nullable(_)
                | TypeDesc::Null => desc,
                required @ TypeDesc::Literal(_)
                | required @ TypeDesc::Unique { .. }
                | required @ TypeDesc::Num(_)
                | required @ TypeDesc::Bool
                | required @ TypeDesc::Char
                | required @ TypeDesc::Str
                | required @ TypeDesc::Bytes
                | required @ TypeDesc::Decimal
                | required @ TypeDesc::BigInt
                | required @ TypeDesc::Callable
                | required @ TypeDesc::Kind(_)
                | required @ TypeDesc::Array(_)
                | required @ TypeDesc::Map(_, _)
                | required @ TypeDesc::Set(_)
                | required @ TypeDesc::Tuple(_)
                | required @ TypeDesc::Class { .. }
                | required @ TypeDesc::Enum { .. }
                | required @ TypeDesc::Args { .. }
                | required @ TypeDesc::Object(_)
                | required @ TypeDesc::Interface { .. }
                | required @ TypeDesc::Union(_)
                | required @ TypeDesc::Enclosing { .. }
                    if *defaulted =>
                {
                    TypeDesc::Nullable(Box::new(required))
                }
                required @ TypeDesc::Literal(_)
                | required @ TypeDesc::Unique { .. }
                | required @ TypeDesc::Num(_)
                | required @ TypeDesc::Bool
                | required @ TypeDesc::Char
                | required @ TypeDesc::Str
                | required @ TypeDesc::Bytes
                | required @ TypeDesc::Decimal
                | required @ TypeDesc::BigInt
                | required @ TypeDesc::Callable
                | required @ TypeDesc::Kind(_)
                | required @ TypeDesc::Array(_)
                | required @ TypeDesc::Map(_, _)
                | required @ TypeDesc::Set(_)
                | required @ TypeDesc::Tuple(_)
                | required @ TypeDesc::Class { .. }
                | required @ TypeDesc::Enum { .. }
                | required @ TypeDesc::Args { .. }
                | required @ TypeDesc::Object(_)
                | required @ TypeDesc::Interface { .. }
                | required @ TypeDesc::Union(_)
                | required @ TypeDesc::Enclosing { .. } => required,
            })
        })
        .collect::<Result<_>>()?;
    let rest = match (f.has_rest, f.params.last()) {
        (true, Some(BackendTy::Array(el))) => {
            fixed.pop();
            Some(describer.of(*el)?)
        }
        (true, Some(_)) => {
            fixed.pop();
            None
        }
        (true, None) | (false, _) => None,
    };
    if fixed.iter().all(TypeDesc::is_any) && rest.as_ref().is_none_or(TypeDesc::is_any) {
        return Ok(None);
    }
    let desc = TypeDesc::Args {
        fixed,
        rest: rest.map(Box::new),
    };
    Ok(Some(ParamContract {
        desc: desc.encode(),
        witnesses: describer
            .witnesses
            .iter()
            .map(|name| global_name(tir, name))
            .collect(),
    }))
}
