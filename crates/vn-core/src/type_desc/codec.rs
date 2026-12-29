use super::*;
mod decoding;

pub(super) fn encode_bindings(bindings: &[Binding], out: &mut String) {
    out.push_str(&bindings.len().to_string());
    out.push(';');
    for binding in bindings {
        out.push_str(&binding.owner.to_string());
        out.push(':');
        encode_args(&binding.args, out);
    }
}

pub(super) fn encode_args(args: &[TypeDesc], out: &mut String) {
    out.push_str(&args.len().to_string());
    out.push(';');
    for arg in args {
        arg.encode_into(out);
    }
}

pub(super) fn encode_fields(fields: &[FieldDesc], out: &mut String) {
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

pub(super) fn take_until<'a>(rest: &mut &'a str, stop: char) -> Option<&'a str> {
    let at = rest.find(stop)?;
    let head = &rest[..at];
    *rest = &rest[at + stop.len_utf8()..];
    Some(head)
}

impl ClassRef {
    pub(super) fn encode_into(&self, out: &mut String) {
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
}

impl TypeDesc {
    pub fn encode(&self) -> String {
        let mut out = String::new();
        self.encode_into(&mut out);
        out
    }

    pub(super) fn encode_into(&self, out: &mut String) {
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
            TypeDesc::Enum {
                class,
                name,
                plain,
                args,
            } => {
                out.push(if *plain { 'e' } else { 'E' });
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
}
