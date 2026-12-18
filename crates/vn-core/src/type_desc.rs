use std::fmt;

mod equivalence;
mod literal;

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

    fn encode_into(&self, out: &mut String) {
        match self {
            ClassRef::Home(home) => {
                out.push('h');
                out.push_str(&home.len().to_string());
                out.push(':');
                out.push_str(home);
            }
            ClassRef::Id(id) => {
                out.push('i');
                out.push_str(&id.to_string());
                out.push(':');
            }
        }
    }

    fn decode(rest: &mut &str) -> Option<ClassRef> {
        let tag = rest.chars().next()?;
        *rest = &rest[tag.len_utf8()..];
        match tag {
            'h' => {
                let length: usize = take_until(rest, ':')?.parse().ok()?;
                let home = rest.get(..length)?.to_string();
                *rest = &rest[length..];
                Some(ClassRef::Home(home))
            }
            'i' => Some(ClassRef::Id(take_until(rest, ':')?.parse().ok()?)),
            _ => None,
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
            TypeDesc::Enum { class, name, args } => TypeDesc::Enum {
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

    pub fn encode(&self) -> String {
        let mut out = String::new();
        self.encode_into(&mut out);
        out
    }

    fn encode_into(&self, out: &mut String) {
        match self {
            TypeDesc::Any => out.push('*'),
            TypeDesc::Literal(value) => literal::encode(value, out),
            TypeDesc::Unique { name, base } => {
                out.push('Q');
                out.push_str(&name.len().to_string());
                out.push(':');
                out.push_str(name);
                base.encode_into(out);
            }
            TypeDesc::Num(kind) => {
                out.push('N');
                out.push_str(kind.name());
                out.push(';');
            }
            TypeDesc::Bool => out.push('b'),
            TypeDesc::Char => out.push('c'),
            TypeDesc::Str => out.push('s'),
            TypeDesc::Bytes => out.push('y'),
            TypeDesc::Decimal => out.push('d'),
            TypeDesc::BigInt => out.push('g'),
            TypeDesc::Callable { params, ret } => {
                out.push('F');
                params.encode_into(out);
                ret.encode_into(out);
            }
            TypeDesc::Handle { kind, element } => {
                out.push('W');
                out.push_str(kind.name());
                out.push(';');
                element.encode_into(out);
            }
            TypeDesc::Kind(kind) => {
                out.push('K');
                out.push_str(kind.name());
                out.push(';');
            }
            TypeDesc::Array(el) => {
                out.push('[');
                el.encode_into(out);
            }
            TypeDesc::Map(k, v) => {
                out.push('M');
                k.encode_into(out);
                v.encode_into(out);
            }
            TypeDesc::Set(el) => {
                out.push('Z');
                el.encode_into(out);
            }
            TypeDesc::Tuple(els) => {
                out.push('T');
                out.push_str(&els.len().to_string());
                out.push(';');
                for el in els {
                    el.encode_into(out);
                }
            }
            TypeDesc::Class {
                class,
                name,
                level,
                args,
                heritage,
                fields,
            } => {
                out.push('C');
                class.encode_into(out);
                out.push_str(&level.to_string());
                out.push(':');
                out.push_str(name);
                out.push(';');
                encode_args(args, out);
                encode_bindings(heritage, out);
                encode_fields(fields, out);
            }
            TypeDesc::Enum { class, name, args } => {
                out.push('E');
                class.encode_into(out);
                out.push_str(name);
                out.push(';');
                encode_args(args, out);
            }
            TypeDesc::Nullable(inner) => {
                out.push('?');
                inner.encode_into(out);
            }
            TypeDesc::Null => out.push('n'),
            TypeDesc::Union(alternatives) => {
                out.push('U');
                out.push_str(&alternatives.len().to_string());
                out.push(';');
                for alternative in alternatives {
                    alternative.encode_into(out);
                }
            }
            TypeDesc::Args { fixed, rest } => {
                out.push('A');
                out.push_str(&fixed.len().to_string());
                out.push(';');
                for el in fixed {
                    el.encode_into(out);
                }
                match rest {
                    Some(el) => {
                        out.push('+');
                        el.encode_into(out);
                    }
                    None => out.push('.'),
                }
            }
            TypeDesc::Enclosing { up, name } => {
                out.push('R');
                out.push_str(&up.to_string());
                out.push(':');
                out.push_str(name);
                out.push(';');
            }
            TypeDesc::Param { owner, index, name } => {
                out.push('P');
                out.push_str(&owner.to_string());
                out.push(':');
                out.push_str(&index.to_string());
                out.push(':');
                out.push_str(name);
                out.push(';');
            }
            TypeDesc::Instance(bindings) => {
                out.push('I');
                encode_bindings(bindings, out);
            }
            TypeDesc::Object(fields) => {
                out.push('O');
                encode_fields(fields, out);
            }
            TypeDesc::Interface { key, name } => {
                out.push('H');
                out.push_str(&key.len().to_string());
                out.push(':');
                out.push_str(key);
                out.push_str(name);
                out.push(';');
            }
        }
    }

    pub fn decode(text: &str) -> Option<TypeDesc> {
        let mut rest = text;
        let desc = decode_one(&mut rest)?;
        rest.is_empty().then_some(desc)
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

fn encode_bindings(bindings: &[Binding], out: &mut String) {
    out.push_str(&bindings.len().to_string());
    out.push(';');
    for binding in bindings {
        out.push_str(&binding.owner.to_string());
        out.push(':');
        encode_args(&binding.args, out);
    }
}

fn decode_bindings(rest: &mut &str) -> Option<Vec<Binding>> {
    let count: usize = take_until(rest, ';')?.parse().ok()?;
    let mut bindings = Vec::with_capacity(count);
    for _ in 0..count {
        let owner = take_until(rest, ':')?.parse().ok()?;
        let args = decode_args(rest)?;
        bindings.push(Binding { owner, args });
    }
    Some(bindings)
}

fn encode_args(args: &[TypeDesc], out: &mut String) {
    out.push_str(&args.len().to_string());
    out.push(';');
    for arg in args {
        arg.encode_into(out);
    }
}

fn decode_args(rest: &mut &str) -> Option<Vec<TypeDesc>> {
    let count: usize = take_until(rest, ';')?.parse().ok()?;
    let mut args = Vec::with_capacity(count);
    for _ in 0..count {
        args.push(decode_one(rest)?);
    }
    Some(args)
}

fn encode_fields(fields: &[FieldDesc], out: &mut String) {
    out.push_str(&fields.len().to_string());
    out.push(';');
    for field in fields {
        out.push_str(&field.name.len().to_string());
        out.push(':');
        out.push_str(&field.name);
        out.push(match (field.optional, field.readonly) {
            (false, false) => '!',
            (true, false) => '~',
            (false, true) => '^',
            (true, true) => '?',
        });
        field.ty.encode_into(out);
    }
}

fn decode_fields(rest: &mut &str) -> Option<Vec<FieldDesc>> {
    let count: usize = take_until(rest, ';')?.parse().ok()?;
    let mut fields = Vec::with_capacity(count);
    for _ in 0..count {
        let len: usize = take_until(rest, ':')?.parse().ok()?;
        let name = rest.get(..len)?.to_string();
        *rest = &rest[len..];
        let marker = rest.chars().next()?;
        *rest = &rest[marker.len_utf8()..];
        let optional = match marker {
            '~' | '?' => true,
            '!' | '^' => false,
            _ => return None,
        };
        fields.push(FieldDesc {
            name,
            ty: decode_one(rest)?,
            readonly: matches!(marker, '^' | '?'),
            optional,
        });
    }
    Some(fields)
}

fn take_until<'a>(rest: &mut &'a str, stop: char) -> Option<&'a str> {
    let at = rest.find(stop)?;
    let head = &rest[..at];
    *rest = &rest[at + stop.len_utf8()..];
    Some(head)
}

fn decode_one(rest: &mut &str) -> Option<TypeDesc> {
    let tag = rest.chars().next()?;
    *rest = &rest[tag.len_utf8()..];
    Some(match tag {
        '*' => TypeDesc::Any,
        'L' => TypeDesc::Literal(literal::decode(rest)?),
        'Q' => {
            let length: usize = take_until(rest, ':')?.parse().ok()?;
            let name = rest.get(..length)?.to_string();
            *rest = &rest[length..];
            TypeDesc::Unique {
                name,
                base: Box::new(decode_one(rest)?),
            }
        }
        'N' => TypeDesc::Num(crate::NumKind::of(take_until(rest, ';')?)?),
        'b' => TypeDesc::Bool,
        'c' => TypeDesc::Char,
        's' => TypeDesc::Str,
        'y' => TypeDesc::Bytes,
        'd' => TypeDesc::Decimal,
        'g' => TypeDesc::BigInt,
        'F' => {
            let params = decode_one(rest)?;
            let ret = decode_one(rest)?;
            TypeDesc::Callable {
                params: Box::new(params),
                ret: Box::new(ret),
            }
        }
        'W' => {
            let name = take_until(rest, ';')?;
            let kind = (0..=u8::MAX)
                .map_while(crate::RuntimeKind::from_u8)
                .find(|kind| kind.name() == name)?;
            TypeDesc::Handle {
                kind,
                element: Box::new(decode_one(rest)?),
            }
        }
        'K' => {
            let name = take_until(rest, ';')?;
            TypeDesc::Kind(
                (0..=u8::MAX)
                    .map_while(crate::RuntimeKind::from_u8)
                    .find(|kind| kind.name() == name)?,
            )
        }
        '[' => TypeDesc::Array(Box::new(decode_one(rest)?)),
        'M' => {
            let k = decode_one(rest)?;
            let v = decode_one(rest)?;
            TypeDesc::Map(Box::new(k), Box::new(v))
        }
        'Z' => TypeDesc::Set(Box::new(decode_one(rest)?)),
        'T' => {
            let count: usize = take_until(rest, ';')?.parse().ok()?;
            let mut els = Vec::with_capacity(count);
            for _ in 0..count {
                els.push(decode_one(rest)?);
            }
            TypeDesc::Tuple(els)
        }
        'C' => {
            let class = ClassRef::decode(rest)?;
            let level = take_until(rest, ':')?.parse().ok()?;
            let name = take_until(rest, ';')?.to_string();
            let args = decode_args(rest)?;
            let heritage = decode_bindings(rest)?;
            let fields = decode_fields(rest)?;
            TypeDesc::Class {
                class,
                name,
                level,
                args,
                heritage,
                fields,
            }
        }
        'E' => {
            let class = ClassRef::decode(rest)?;
            let name = take_until(rest, ';')?.to_string();
            let args = decode_args(rest)?;
            TypeDesc::Enum { class, name, args }
        }
        '?' => TypeDesc::Nullable(Box::new(decode_one(rest)?)),
        'n' => TypeDesc::Null,
        'U' => {
            let count: usize = take_until(rest, ';')?.parse().ok()?;
            let mut alternatives = Vec::with_capacity(count);
            for _ in 0..count {
                alternatives.push(decode_one(rest)?);
            }
            TypeDesc::Union(alternatives)
        }
        'A' => {
            let count: usize = take_until(rest, ';')?.parse().ok()?;
            let mut fixed = Vec::with_capacity(count);
            for _ in 0..count {
                fixed.push(decode_one(rest)?);
            }
            let marker = rest.chars().next()?;
            *rest = &rest[marker.len_utf8()..];
            let tail = match marker {
                '+' => Some(Box::new(decode_one(rest)?)),
                '.' => None,
                _ => return None,
            };
            TypeDesc::Args { fixed, rest: tail }
        }
        'R' => {
            let up = take_until(rest, ':')?.parse().ok()?;
            let name = take_until(rest, ';')?.to_string();
            TypeDesc::Enclosing { up, name }
        }
        'P' => {
            let owner = take_until(rest, ':')?.parse().ok()?;
            let index = take_until(rest, ':')?.parse().ok()?;
            let name = take_until(rest, ';')?.to_string();
            TypeDesc::Param { owner, index, name }
        }
        'I' => TypeDesc::Instance(decode_bindings(rest)?),
        'O' => TypeDesc::Object(decode_fields(rest)?),
        'H' => {
            let length: usize = take_until(rest, ':')?.parse().ok()?;
            let key = rest.get(..length)?.to_string();
            *rest = &rest[length..];
            let name = take_until(rest, ';')?.to_string();
            TypeDesc::Interface { key, name }
        }
        _ => return None,
    })
}

impl fmt::Display for TypeDesc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TypeDesc::Any => f.write_str("unknown"),
            TypeDesc::Literal(value) => literal::display(value, f),
            TypeDesc::Unique { name, .. } => f.write_str(name.rsplit("::").next().unwrap_or(name)),
            TypeDesc::Num(kind) => f.write_str(kind.name()),
            TypeDesc::Bool => f.write_str("bool"),
            TypeDesc::Char => f.write_str("char"),
            TypeDesc::Str => f.write_str("str"),
            TypeDesc::Bytes => f.write_str("bytes"),
            TypeDesc::Decimal => f.write_str("decimal"),
            TypeDesc::BigInt => f.write_str("bigint"),
            TypeDesc::Callable { params, ret } => write!(f, "{params} => {ret}"),
            TypeDesc::Handle { kind, element } => write!(f, "{}<{element}>", kind.name()),
            TypeDesc::Kind(kind) => f.write_str(kind.name()),
            TypeDesc::Array(el) => match **el {
                TypeDesc::Union(_) | TypeDesc::Callable { .. } => write!(f, "({el})[]"),
                TypeDesc::Any
                | TypeDesc::Literal(_)
                | TypeDesc::Unique { .. }
                | TypeDesc::Num(_)
                | TypeDesc::Bool
                | TypeDesc::Char
                | TypeDesc::Str
                | TypeDesc::Bytes
                | TypeDesc::Decimal
                | TypeDesc::BigInt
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
                | TypeDesc::Args { .. }
                | TypeDesc::Object(_)
                | TypeDesc::Interface { .. }
                | TypeDesc::Enclosing { .. }
                | TypeDesc::Param { .. }
                | TypeDesc::Instance(_) => write!(f, "{el}[]"),
            },
            TypeDesc::Map(k, v) => write!(f, "Map<{k}, {v}>"),
            TypeDesc::Set(el) => write!(f, "Set<{el}>"),
            TypeDesc::Tuple(els) => {
                f.write_str("[")?;
                for (i, el) in els.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{el}")?;
                }
                f.write_str("]")
            }
            TypeDesc::Class { name, args, .. } | TypeDesc::Enum { name, args, .. } => {
                f.write_str(name)?;
                if args.is_empty() {
                    return Ok(());
                }
                f.write_str("<")?;
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{arg}")?;
                }
                f.write_str(">")
            }
            TypeDesc::Interface { name, .. } => f.write_str(name),
            TypeDesc::Nullable(inner) => write!(f, "{inner}?"),
            TypeDesc::Null => f.write_str("null"),
            TypeDesc::Union(alternatives) => {
                for (i, alternative) in alternatives.iter().enumerate() {
                    if i > 0 {
                        f.write_str(" | ")?;
                    }
                    write!(f, "{alternative}")?;
                }
                Ok(())
            }
            TypeDesc::Args { fixed, rest } => {
                f.write_str("(")?;
                for (i, el) in fixed.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{el}")?;
                }
                if let Some(el) = rest {
                    if !fixed.is_empty() {
                        f.write_str(", ")?;
                    }
                    write!(f, "...{el}")?;
                }
                f.write_str(")")
            }
            TypeDesc::Enclosing { name, .. } | TypeDesc::Param { name, .. } => f.write_str(name),
            TypeDesc::Instance(_) => f.write_str("instance"),
            TypeDesc::Object(fields) => {
                f.write_str("{ ")?;
                for (i, field) in fields.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    if let (true, TypeDesc::Nullable(present)) = (field.optional, &field.ty) {
                        write!(f, "{}?: {present}", field.name)?;
                    } else {
                        let mark = if field.optional { "?" } else { "" };
                        write!(f, "{}{mark}: {}", field.name, field.ty)?;
                    }
                }
                f.write_str(" }")
            }
        }
    }
}
