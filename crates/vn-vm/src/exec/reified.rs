use crate::exec::conform::Scope;
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;
use vn_core::type_desc::FieldDesc;
use vn_core::TypeDesc;

pub(crate) fn identity(
    heap: &Heap,
    desc: &TypeDesc,
    scope: Option<&Scope>,
    witnesses: &[VmValue],
) -> u32 {
    let canonical = Canon { heap, witnesses }.of(desc, scope, 0);
    heap.intern_type(canonical)
}

struct Canon<'a> {
    heap: &'a Heap,
    witnesses: &'a [VmValue],
}

impl Canon<'_> {
    fn class_identity(&self, witness: u32) -> u32 {
        let class = self.witnesses.get(witness as usize);
        if let Some(at) = class.and_then(|v| self.heap.heap_ref(*v))
            && let Some(HeapObj::Class(class)) = self.heap.get(at)
        {
            return class.id;
        }
        u32::MAX
    }

    fn all(&self, descs: &[TypeDesc], scope: Option<&Scope>, depth: u32) -> Vec<TypeDesc> {
        descs.iter().map(|d| self.of(d, scope, depth)).collect()
    }

    fn boxed(&self, desc: &TypeDesc, scope: Option<&Scope>, depth: u32) -> Box<TypeDesc> {
        Box::new(self.of(desc, scope, depth))
    }

    fn of(&self, desc: &TypeDesc, scope: Option<&Scope>, depth: u32) -> TypeDesc {
        match desc {
            TypeDesc::Class { witness, name } => TypeDesc::Class {
                witness: self.class_identity(*witness),
                name: name.clone(),
            },
            TypeDesc::Enum { witness, name } => TypeDesc::Enum {
                witness: self.class_identity(*witness),
                name: name.clone(),
            },
            TypeDesc::Array(el) => TypeDesc::Array(self.boxed(el, scope, depth)),
            TypeDesc::Set(el) => TypeDesc::Set(self.boxed(el, scope, depth)),
            TypeDesc::Map(k, v) => {
                TypeDesc::Map(self.boxed(k, scope, depth), self.boxed(v, scope, depth))
            }
            TypeDesc::Nullable(inner) => TypeDesc::Nullable(self.boxed(inner, scope, depth)),
            TypeDesc::Tuple(els) => TypeDesc::Tuple(self.all(els, scope, depth)),
            TypeDesc::Args { fixed, rest } => TypeDesc::Args {
                fixed: self.all(fixed, scope, depth),
                rest: rest.as_ref().map(|r| self.boxed(r, scope, depth)),
            },
            TypeDesc::Union(alternatives) => {
                TypeDesc::Union(self.all(alternatives, scope, depth + 1))
            }
            TypeDesc::Object(fields) => {
                let mut fields: Vec<FieldDesc> = fields
                    .iter()
                    .map(|field| FieldDesc {
                        name: field.name.clone(),
                        ty: self.of(&field.ty, scope, depth + 1),
                        optional: field.optional,
                        readonly: field.readonly,
                    })
                    .collect();
                fields.sort_by(|a, b| a.name.cmp(&b.name));
                TypeDesc::Object(fields)
            }
            TypeDesc::Enclosing { up, .. } => {
                if *up < depth {
                    return desc.clone();
                }
                let mut target = scope;
                for _ in depth..*up {
                    target = target.and_then(|s| s.parent);
                }
                match target {
                    Some(target) => self.of(target.desc, target.parent, 0),
                    None => TypeDesc::Erased,
                }
            }
            TypeDesc::Any
            | TypeDesc::Erased
            | TypeDesc::Literal(_)
            | TypeDesc::Num(_)
            | TypeDesc::Bool
            | TypeDesc::Char
            | TypeDesc::Str
            | TypeDesc::Bytes
            | TypeDesc::Decimal
            | TypeDesc::BigInt
            | TypeDesc::Callable
            | TypeDesc::Kind(_)
            | TypeDesc::Null => desc.clone(),
        }
    }
}
