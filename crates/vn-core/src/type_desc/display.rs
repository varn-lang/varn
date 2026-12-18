use super::*;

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
