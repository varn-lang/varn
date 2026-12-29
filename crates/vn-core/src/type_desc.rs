use std::fmt;

mod codec;
mod equivalence;
mod literal;
use codec::*;
mod display;
mod element_storage;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClassRef {
    Home(String),
    Id(u32),
}

impl ClassRef {
    pub fn id(&self) -> Option<u32> {
        match self {
            ClassRef::Id(id) => Some(*id),
            ClassRef::Home(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeDesc {
    Any,
    Literal(crate::TypeLiteral<String>),
    Unique {
        name: String,
        base: Box<TypeDesc>,
    },
    Num(crate::NumKind),
    Bool,
    Char,
    Str,
    Bytes,
    Decimal,
    BigInt,
    Callable {
        params: Box<TypeDesc>,
        ret: Box<TypeDesc>,
    },
    Handle {
        kind: crate::RuntimeKind,
        element: Box<TypeDesc>,
    },
    Kind(crate::RuntimeKind),
    Array(Box<TypeDesc>),
    Map(Box<TypeDesc>, Box<TypeDesc>),
    Set(Box<TypeDesc>),
    Tuple(Vec<TypeDesc>),
    Class {
        class: ClassRef,
        name: String,
        level: u32,
        args: Vec<TypeDesc>,
        heritage: Vec<Binding>,
        fields: Vec<FieldDesc>,
    },
    Enum {
        class: ClassRef,
        name: String,
        plain: bool,
        args: Vec<TypeDesc>,
    },
    Nullable(Box<TypeDesc>),
    Null,
    Union(Vec<TypeDesc>),
    Args {
        fixed: Vec<TypeDesc>,
        rest: Option<Box<TypeDesc>>,
    },
    Object(Vec<FieldDesc>),
    Interface {
        key: String,
        name: String,
    },
    Enclosing {
        up: u32,
        name: String,
    },
    Param {
        owner: u32,
        index: u32,
        name: String,
    },
    Instance(Vec<Binding>),
}

pub const FUNCTION_BINDING: u32 = u32::MAX - 1;
pub const UNCLAIMED_OWNER: u32 = u32::MAX;
pub const MAX_FUNCTION_SCOPES: u32 = 256;

pub const fn function_scope(depth: u32) -> u32 {
    FUNCTION_BINDING - depth
}

pub const fn is_function_scope(owner: u32) -> bool {
    owner > FUNCTION_BINDING - MAX_FUNCTION_SCOPES
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub owner: u32,
    pub args: Vec<TypeDesc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldDesc {
    pub name: String,
    pub ty: TypeDesc,
    pub optional: bool,
    pub readonly: bool,
}

impl TypeDesc {
    pub fn unclaimed(index: u32, name: &str) -> TypeDesc {
        TypeDesc::Param {
            owner: UNCLAIMED_OWNER,
            index,
            name: name.to_string(),
        }
    }

    pub fn is_any(&self) -> bool {
        matches!(self, TypeDesc::Any)
    }

    pub fn rewrite(&self, replace: &mut dyn FnMut(&TypeDesc) -> Option<TypeDesc>) -> TypeDesc {
        if let Some(replaced) = replace(self) {
            return replaced;
        }
        match self {
            TypeDesc::Array(inner) => TypeDesc::Array(Box::new(inner.rewrite(replace))),
            TypeDesc::Callable { params, ret } => TypeDesc::Callable {
                params: Box::new(params.rewrite(replace)),
                ret: Box::new(ret.rewrite(replace)),
            },
            TypeDesc::Handle { kind, element } => TypeDesc::Handle {
                kind: *kind,
                element: Box::new(element.rewrite(replace)),
            },
            TypeDesc::Set(inner) => TypeDesc::Set(Box::new(inner.rewrite(replace))),
            TypeDesc::Nullable(inner) => TypeDesc::Nullable(Box::new(inner.rewrite(replace))),
            TypeDesc::Map(key, value) => TypeDesc::Map(
                Box::new(key.rewrite(replace)),
                Box::new(value.rewrite(replace)),
            ),
            TypeDesc::Tuple(els) => {
                TypeDesc::Tuple(els.iter().map(|el| el.rewrite(replace)).collect())
            }
            TypeDesc::Union(els) => {
                TypeDesc::Union(els.iter().map(|el| el.rewrite(replace)).collect())
            }
            TypeDesc::Object(fields) => TypeDesc::Object(
                fields
                    .iter()
                    .map(|field| FieldDesc {
                        name: field.name.clone(),
                        ty: field.ty.rewrite(replace),
                        optional: field.optional,
                        readonly: field.readonly,
                    })
                    .collect(),
            ),
            TypeDesc::Class {
                class,
                name,
                level,
                args,
                heritage,
                fields,
            } => TypeDesc::Class {
                class: class.clone(),
                name: name.clone(),
                level: *level,
                args: args.iter().map(|arg| arg.rewrite(replace)).collect(),
                heritage: rewrite_bindings(heritage, replace),
                fields: fields
                    .iter()
                    .map(|field| FieldDesc {
                        name: field.name.clone(),
                        ty: field.ty.rewrite(replace),
                        optional: field.optional,
                        readonly: field.readonly,
                    })
                    .collect(),
            },
            TypeDesc::Enum {
                class,
                name,
                plain,
                args,
            } => TypeDesc::Enum {
                plain: *plain,
                class: class.clone(),
                name: name.clone(),
                args: args.iter().map(|arg| arg.rewrite(replace)).collect(),
            },
            TypeDesc::Args { fixed, rest } => TypeDesc::Args {
                fixed: fixed.iter().map(|el| el.rewrite(replace)).collect(),
                rest: rest.as_ref().map(|r| Box::new(r.rewrite(replace))),
            },
            TypeDesc::Instance(bindings) => TypeDesc::Instance(rewrite_bindings(bindings, replace)),
            TypeDesc::Any
            | TypeDesc::Param { .. }
            | TypeDesc::Literal(_)
            | TypeDesc::Unique { .. }
            | TypeDesc::Num(_)
            | TypeDesc::Bool
            | TypeDesc::Char
            | TypeDesc::Str
            | TypeDesc::Bytes
            | TypeDesc::Decimal
            | TypeDesc::BigInt
            | TypeDesc::Kind(_)
            | TypeDesc::Interface { .. }
            | TypeDesc::Null
            | TypeDesc::Enclosing { .. } => self.clone(),
        }
    }

    pub fn peeled(&self) -> &TypeDesc {
        match self {
            TypeDesc::Unique { base, .. } => base.peeled(),
            TypeDesc::Any
            | TypeDesc::Literal(_)
            | TypeDesc::Num(_)
            | TypeDesc::Bool
            | TypeDesc::Char
            | TypeDesc::Str
            | TypeDesc::Bytes
            | TypeDesc::Decimal
            | TypeDesc::BigInt
            | TypeDesc::Callable { .. }
            | TypeDesc::Handle { .. }
            | TypeDesc::Kind(_)
            | TypeDesc::Array(_)
            | TypeDesc::Map(..)
            | TypeDesc::Set(_)
            | TypeDesc::Tuple(_)
            | TypeDesc::Class { .. }
            | TypeDesc::Enum { .. }
            | TypeDesc::Nullable(_)
            | TypeDesc::Null
            | TypeDesc::Union(_)
            | TypeDesc::Args { .. }
            | TypeDesc::Object(_)
            | TypeDesc::Interface { .. }
            | TypeDesc::Enclosing { .. }
            | TypeDesc::Param { .. }
            | TypeDesc::Instance(_) => self,
        }
    }

    pub fn holds_collections(&self) -> bool {
        let is_one =
            |d: &TypeDesc| matches!(d, TypeDesc::Array(_) | TypeDesc::Map(..) | TypeDesc::Set(_));
        let reaches = |d: &TypeDesc| is_one(d) || d.holds_collections();
        match self {
            TypeDesc::Array(inner) | TypeDesc::Set(inner) => reaches(inner),
            TypeDesc::Nullable(inner) => reaches(inner),
            TypeDesc::Map(key, value) => reaches(key) || reaches(value),
            TypeDesc::Tuple(els) | TypeDesc::Union(els) => els.iter().any(reaches),
            TypeDesc::Object(fields) => fields.iter().any(|field| reaches(&field.ty)),
            TypeDesc::Args { fixed, rest } => {
                fixed.iter().any(reaches) || rest.as_ref().is_some_and(|r| reaches(r))
            }
            TypeDesc::Enclosing { .. } => true,
            TypeDesc::Any
            | TypeDesc::Param { .. }
            | TypeDesc::Instance(_)
            | TypeDesc::Literal(_)
            | TypeDesc::Unique { .. }
            | TypeDesc::Num(_)
            | TypeDesc::Bool
            | TypeDesc::Char
            | TypeDesc::Str
            | TypeDesc::Bytes
            | TypeDesc::Decimal
            | TypeDesc::BigInt
            | TypeDesc::Callable { .. }
            | TypeDesc::Handle { .. }
            | TypeDesc::Kind(_)
            | TypeDesc::Class { .. }
            | TypeDesc::Enum { .. }
            | TypeDesc::Interface { .. }
            | TypeDesc::Null => false,
        }
    }

    pub fn is_closed(&self) -> bool {
        match self {
            TypeDesc::Param { .. } => false,
            TypeDesc::Array(inner) | TypeDesc::Set(inner) | TypeDesc::Nullable(inner) => {
                inner.is_closed()
            }
            TypeDesc::Map(key, value) => key.is_closed() && value.is_closed(),
            TypeDesc::Callable { params, ret } => params.is_closed() && ret.is_closed(),
            TypeDesc::Handle { element, .. } => element.is_closed(),
            TypeDesc::Tuple(els) | TypeDesc::Union(els) => els.iter().all(TypeDesc::is_closed),
            TypeDesc::Object(fields) => fields.iter().all(|field| field.ty.is_closed()),
            TypeDesc::Args { fixed, rest } => {
                fixed.iter().all(TypeDesc::is_closed) && rest.as_ref().is_none_or(|r| r.is_closed())
            }
            TypeDesc::Class { args, .. } | TypeDesc::Enum { args, .. } => {
                args.iter().all(TypeDesc::is_closed)
            }
            TypeDesc::Any
            | TypeDesc::Instance(_)
            | TypeDesc::Literal(_)
            | TypeDesc::Unique { .. }
            | TypeDesc::Num(_)
            | TypeDesc::Bool
            | TypeDesc::Char
            | TypeDesc::Str
            | TypeDesc::Bytes
            | TypeDesc::Decimal
            | TypeDesc::BigInt
            | TypeDesc::Kind(_)
            | TypeDesc::Interface { .. }
            | TypeDesc::Null
            | TypeDesc::Enclosing { .. } => true,
        }
    }
}

fn rewrite_bindings(
    bindings: &[Binding],
    replace: &mut dyn FnMut(&TypeDesc) -> Option<TypeDesc>,
) -> Vec<Binding> {
    bindings
        .iter()
        .map(|binding| Binding {
            owner: binding.owner,
            args: binding.args.iter().map(|a| a.rewrite(replace)).collect(),
        })
        .collect()
}
