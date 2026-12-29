use super::*;

pub(in super::super) fn decode_bindings(rest: &mut &str) -> Option<Vec<Binding>> {
    let count: usize = take_until(rest, ';')?.parse().ok()?;
    let mut bindings = Vec::with_capacity(count);
    for _ in 0..count {
        let owner = take_until(rest, ':')?.parse().ok()?;
        let args = decode_args(rest)?;
        bindings.push(Binding { owner, args });
    }
    Some(bindings)
}

pub(in super::super) fn decode_args(rest: &mut &str) -> Option<Vec<TypeDesc>> {
    let count: usize = take_until(rest, ';')?.parse().ok()?;
    let mut args = Vec::with_capacity(count);
    for _ in 0..count {
        args.push(decode_one(rest)?);
    }
    Some(args)
}

pub(in super::super) fn decode_fields(rest: &mut &str) -> Option<Vec<FieldDesc>> {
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

pub(in super::super) fn decode_one(rest: &mut &str) -> Option<TypeDesc> {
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
        kind @ ('E' | 'e') => {
            let class = ClassRef::decode(rest)?;
            let name = take_until(rest, ';')?.to_string();
            let args = decode_args(rest)?;
            TypeDesc::Enum {
                class,
                name,
                plain: kind == 'e',
                args,
            }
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

impl ClassRef {
    pub(in super::super) fn decode(rest: &mut &str) -> Option<ClassRef> {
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

impl TypeDesc {
    pub fn decode(text: &str) -> Option<TypeDesc> {
        let mut rest = text;
        let desc = decode_one(&mut rest)?;
        rest.is_empty().then_some(desc)
    }
}
