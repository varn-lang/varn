use crate::exec::conform::{mismatch, parse_descriptor, Scope, UNPROVABLE};
use crate::heap::{Birth, Heap, HeapObj};
use crate::value::VmValue;
use vn_core::type_desc::{Binding, FieldDesc, FUNCTION_BINDING};
use vn_core::TypeDesc;
use vn_types::NativeFnResult;

pub(crate) fn identity(
    heap: &Heap,
    desc: &TypeDesc,
    scope: Option<&Scope>,
    witnesses: &[VmValue],
) -> u32 {
    let canonical = Canon {
        heap,
        witnesses,
        receiver: 0,
        class: None,
    }
    .of(desc, scope, 0);
    heap.intern_type(canonical)
}

pub(crate) fn reify_in(
    heap: &Heap,
    value: VmValue,
    desc: VmValue,
    receiver: VmValue,
    witnesses: &[VmValue],
) -> NativeFnResult {
    let Some(at) = heap
        .heap_ref(value)
        .filter(|&at| matches!(heap.type_id(at), 0 | UNPROVABLE))
    else {
        return Ok(value);
    };
    if !matches!(
        heap.get(at),
        Some(HeapObj::Array(_) | HeapObj::Map(_) | HeapObj::Set(_))
    ) {
        return Ok(value);
    }
    let type_id = born_in(heap, desc, receiver, None, witnesses)?;
    heap.set_type_id(at, if type_id == 0 { UNPROVABLE } else { type_id });
    Ok(value)
}

pub(crate) fn instantiate(
    heap: &Heap,
    value: VmValue,
    desc: VmValue,
    receiver: VmValue,
    witnesses: &[VmValue],
) -> NativeFnResult {
    let [class, witnesses @ ..] = witnesses else {
        return Err(mismatch("instantiate: missing the class".to_string()));
    };
    if let Some(at) = heap.heap_ref(value) {
        let type_id = born_in(heap, desc, receiver, Some(*class), witnesses)?;
        heap.set_type_id(at, type_id);
    }
    Ok(value)
}

pub(crate) fn type_args(
    heap: &Heap,
    receiver: VmValue,
    desc: VmValue,
    witnesses: &[VmValue],
) -> NativeFnResult {
    let type_id = born_in(heap, desc, receiver, None, witnesses)?;
    Ok(VmValue::type_token(type_id))
}

fn born_in(
    heap: &Heap,
    desc: VmValue,
    receiver: VmValue,
    class: Option<VmValue>,
    witnesses: &[VmValue],
) -> Result<u32, vn_types::NativeError> {
    let receiver = receiver
        .token_type()
        .or_else(|| heap.heap_ref(receiver).map(|at| heap.type_id(at)))
        .unwrap_or(0);
    let context = [
        VmValue::from_int(i64::from(receiver)),
        class.unwrap_or_else(VmValue::null),
    ];
    let text = heap.str_repr_borrowed(desc);
    if let Some(birth) = heap.birth(&text, witnesses, &context) {
        return Ok(birth.type_id);
    }
    let parsed = parse_descriptor(&text)?;
    let declared = if let TypeDesc::Nullable(inner) = &*parsed {
        inner
    } else {
        &*parsed
    };
    let canonical = Canon {
        heap,
        witnesses,
        receiver,
        class,
    }
    .of(declared, None, 0);
    let type_id = if canonical.is_closed() {
        heap.intern_type(canonical)
    } else {
        0
    };
    let birth = Birth {
        type_id,
        nested: false,
    };
    heap.remember_birth(&text, witnesses, &context, birth);
    Ok(type_id)
}

struct Canon<'a> {
    heap: &'a Heap,
    witnesses: &'a [VmValue],
    receiver: u32,
    class: Option<VmValue>,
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

    fn ancestor_identity(&self, depth: u32) -> u32 {
        let class = self
            .class
            .and_then(|value| self.heap.heap_ref(value))
            .and_then(|at| self.heap.get(at));
        let Some(HeapObj::Class(class)) = class else {
            return u32::MAX;
        };
        let mut current = class.clone();
        for _ in 0..depth {
            let parent = current.superclass.borrow().clone();
            match parent {
                Some(parent) => current = parent,
                None => return u32::MAX,
            }
        }
        current.id
    }

    fn bound(&self, owner: u32, index: u32) -> TypeDesc {
        let owner = if owner == FUNCTION_BINDING {
            FUNCTION_BINDING
        } else {
            self.class_identity(owner)
        };
        let Some(TypeDesc::Instance(bindings)) = self.heap.type_desc(self.receiver) else {
            return TypeDesc::Erased;
        };
        bindings
            .into_iter()
            .find(|binding| binding.owner == owner)
            .and_then(|binding| binding.args.into_iter().nth(index as usize))
            .unwrap_or(TypeDesc::Erased)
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
            TypeDesc::Param { owner, index, .. } => self.bound(*owner, *index),
            TypeDesc::Instance(bindings) => TypeDesc::Instance(
                bindings
                    .iter()
                    .map(|binding| Binding {
                        owner: if binding.owner == FUNCTION_BINDING {
                            FUNCTION_BINDING
                        } else {
                            self.ancestor_identity(binding.owner)
                        },
                        args: self.all(&binding.args, scope, depth),
                    })
                    .collect(),
            ),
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
