use crate::exec::conform::{parse_descriptor, Scope, UNPROVABLE};
use crate::heap::{Birth, Heap, HeapObj};
use crate::value::VmValue;
use vn_core::type_desc::{Binding, FieldDesc};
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
        token: 0,
    }
    .of(desc, scope, 0);
    heap.intern_type(canonical)
}

pub(crate) fn canonical(
    heap: &Heap,
    desc: &TypeDesc,
    scope: Option<&Scope>,
    witnesses: &[VmValue],
) -> TypeDesc {
    Canon {
        heap,
        witnesses,
        receiver: 0,
        token: 0,
    }
    .of(desc, scope, 0)
}

pub(crate) fn reify_in(
    heap: &Heap,
    value: VmValue,
    desc: VmValue,
    sources: [VmValue; 2],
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
        Some(
            HeapObj::Array(_)
                | HeapObj::Map(_)
                | HeapObj::Set(_)
                | HeapObj::VmClosure(_)
                | HeapObj::NativeFn(..)
                | HeapObj::BoundMethod(_)
                | HeapObj::Task(_)
                | HeapObj::TaskHandle(_)
                | HeapObj::Range(_)
                | HeapObj::Generator(_)
        )
    ) {
        return Ok(value);
    }
    let type_id = born_in(heap, desc, sources, witnesses)?;
    heap.set_type_id(at, if type_id == 0 { UNPROVABLE } else { type_id });
    Ok(value)
}

pub(crate) fn adopt(heap: &Heap, value: VmValue, classes: &[Option<u32>], desc: &str) {
    let Some(at) = heap.heap_ref(value) else {
        return;
    };
    let Some(parsed) = TypeDesc::decode(desc) else {
        return;
    };
    let mut missing = false;
    let resolved = renumber(&parsed, &mut |witness| {
        let id = classes.get(witness as usize).copied().flatten();
        missing |= id.is_none();
        id.unwrap_or(witness)
    });
    if !missing {
        heap.set_type_id(at, heap.intern_type(resolved));
    }
}

pub(crate) fn export(heap: &Heap, value: VmValue) -> Option<(Vec<(String, String)>, String)> {
    let at = heap.heap_ref(value)?;
    let type_id = heap.type_id(at);
    if type_id == 0 || type_id == UNPROVABLE {
        return None;
    }
    let desc = heap.type_desc(type_id)?;
    let mut classes: Vec<(String, String)> = Vec::new();
    let mut unknown = false;
    let portable = renumber(&desc, &mut |class_id| {
        let Some(class) = vn_types::ClassObj::find_by_id(class_id) else {
            unknown = true;
            return 0;
        };
        let named = (class.module.to_string(), class.name.clone());
        match classes.iter().position(|known| *known == named) {
            Some(at) => at as u32,
            None => {
                classes.push(named);
                (classes.len() - 1) as u32
            }
        }
    });
    (!unknown).then(|| (classes, portable.encode()))
}

fn renumber(desc: &TypeDesc, witness: &mut dyn FnMut(u32) -> u32) -> TypeDesc {
    let mut renamed = |node: &TypeDesc| -> Option<TypeDesc> {
        if let TypeDesc::Class {
            witness: id,
            name,
            level,
            args,
            heritage,
            fields,
        } = node
        {
            let id = witness(*id);
            return Some(TypeDesc::Class {
                witness: id,
                name: name.clone(),
                level: *level,
                args: args.iter().map(|arg| renumber(arg, witness)).collect(),
                heritage: heritage
                    .iter()
                    .map(|binding| Binding {
                        owner: binding.owner,
                        args: binding
                            .args
                            .iter()
                            .map(|arg| renumber(arg, witness))
                            .collect(),
                    })
                    .collect(),
                fields: fields
                    .iter()
                    .map(|field| FieldDesc {
                        name: field.name.clone(),
                        ty: renumber(&field.ty, witness),
                        optional: field.optional,
                        readonly: field.readonly,
                    })
                    .collect(),
            });
        }
        if let TypeDesc::Enum {
            witness: id,
            name,
            args,
        } = node
        {
            let id = witness(*id);
            return Some(TypeDesc::Enum {
                witness: id,
                name: name.clone(),
                args: args.iter().map(|arg| renumber(arg, witness)).collect(),
            });
        }
        None
    };
    desc.rewrite(&mut renamed)
}

pub(crate) fn sealed_element(
    heap: &Heap,
    container: VmValue,
    position: usize,
    value: VmValue,
) -> VmValue {
    if !value.carries_type() || value.type_bits() != 0 {
        return value;
    }
    let held = held_type(heap, container);
    let Some(desc) = heap.type_desc(held) else {
        return value;
    };
    let wanted = match (&desc, position) {
        (TypeDesc::Map(key, _), 0) => key,
        (TypeDesc::Map(_, element), _) => element,
        (TypeDesc::Set(element), _) => element,
        (_, _) => return value,
    };
    let TypeDesc::Num(kind) = **wanted else {
        return value;
    };
    match vn_types::vm_value::NARROW_TYPES
        .iter()
        .position(|narrow| *narrow == kind)
    {
        Some(at) => value.with_type(at as u32 + 1),
        None => value,
    }
}

pub(crate) fn held_type(heap: &Heap, value: VmValue) -> u32 {
    if value.carries_type() {
        return value.type_bits();
    }
    heap.heap_ref(value).map_or(0, |at| heap.type_id(at))
}

pub(crate) fn apart(heap: &mut Heap, value: VmValue) -> VmValue {
    if let Some(text) = heap.str_owned(value) {
        return heap.alloc_str_unshared(&text);
    }
    let Some(at) = heap.heap_ref(value) else {
        return value;
    };
    let copy = match heap.get(at) {
        Some(HeapObj::EnumVariant(data)) if data.def.fields.is_empty() => (**data).clone(),
        _ => return value,
    };
    heap.variant_value(copy)
}

pub(crate) fn stamp(heap: &Heap, value: VmValue, token: VmValue) -> NativeFnResult {
    if value.carries_type() {
        return Ok(value.with_type(token.token_type().unwrap_or(0)));
    }
    if let Some(at) = heap
        .heap_ref(value)
        .filter(|&at| matches!(heap.type_id(at), 0 | UNPROVABLE))
    {
        heap.set_type_id(at, token.token_type().unwrap_or(UNPROVABLE));
    }
    Ok(value)
}

impl crate::exec::ctx::ExecCtx {
    pub(crate) fn born(&mut self, value: VmValue, desc: &TypeDesc) {
        let Some(at) = self.heap.heap_ref(value) else {
            return;
        };
        let heap = &self.heap;
        let type_id = *self
            .born_types
            .entry(std::ptr::from_ref(desc) as usize)
            .or_insert_with(|| {
                if desc.is_closed() {
                    identity(heap, desc, None, &[])
                } else {
                    0
                }
            });
        heap.set_type_id(at, type_id);
    }
}

pub(crate) fn constant(heap: &Heap, text: &str) -> VmValue {
    if let Some(birth) = heap.birth(text, &[], &[]) {
        return VmValue::type_token(birth.type_id);
    }
    let type_id = parse_descriptor(text).map_or(0, |desc| identity(heap, &desc, None, &[]));
    heap.remember_birth(
        text,
        &[],
        &[],
        Birth {
            type_id,
            nested: false,
        },
    );
    VmValue::type_token(type_id)
}

pub(crate) fn merge_type_args(heap: &Heap, outer: VmValue, own: VmValue) -> NativeFnResult {
    let bindings = |token: VmValue| match token.token_type().and_then(|id| heap.type_desc(id)) {
        Some(TypeDesc::Instance(bindings)) => bindings,
        Some(_) | None => Vec::new(),
    };
    let mut merged = bindings(own);
    merged.extend(bindings(outer).into_iter().map(|binding| Binding {
        owner: if vn_core::type_desc::is_function_scope(binding.owner) {
            binding.owner - 1
        } else {
            binding.owner
        },
        args: binding.args,
    }));
    Ok(VmValue::type_token(
        heap.intern_type(TypeDesc::Instance(merged)),
    ))
}

pub(crate) fn type_args(
    heap: &Heap,
    sources: [VmValue; 2],
    desc: VmValue,
    witnesses: &[VmValue],
) -> NativeFnResult {
    let type_id = born_in(heap, desc, sources, witnesses)?;
    Ok(VmValue::type_token(type_id))
}

fn born_in(
    heap: &Heap,
    desc: VmValue,
    sources: [VmValue; 2],
    witnesses: &[VmValue],
) -> Result<u32, vn_types::NativeError> {
    let [receiver, token] = sources;
    let receiver = heap.heap_ref(receiver).map_or(0, |at| heap.type_id(at));
    let token = token.token_type().unwrap_or(0);
    let context = [
        VmValue::from_int(i64::from(receiver)),
        VmValue::from_int(i64::from(token)),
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
        token,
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

pub(crate) fn close(
    heap: &Heap,
    desc: VmValue,
    sources: [VmValue; 2],
    witnesses: &[VmValue],
) -> Result<(String, Vec<VmValue>), vn_types::NativeError> {
    let [receiver, token] = sources;
    let parsed = parse_descriptor(&heap.str_repr_borrowed(desc))?;
    let mut closing = Closing {
        heap,
        receiver: heap.heap_ref(receiver).map_or(0, |at| heap.type_id(at)),
        token: token.token_type().unwrap_or(0),
        witnesses: witnesses.to_vec(),
    };
    let closed = closing.declared(&parsed);
    Ok((closed.encode(), closing.witnesses))
}

struct Closing<'a> {
    heap: &'a Heap,
    receiver: u32,
    token: u32,
    witnesses: Vec<VmValue>,
}

impl Closing<'_> {
    fn declared(&mut self, desc: &TypeDesc) -> TypeDesc {
        desc.rewrite(&mut |node| {
            let TypeDesc::Param { owner, index, .. } = node else {
                return None;
            };
            let source = if vn_core::type_desc::is_function_scope(*owner) {
                self.token
            } else {
                self.receiver
            };
            let Some(TypeDesc::Instance(bindings)) = self.heap.type_desc(source) else {
                return None;
            };
            let bound = bindings
                .into_iter()
                .find(|binding| binding.owner == *owner)
                .and_then(|binding| binding.args.into_iter().nth(*index as usize))?;
            Some(self.bound(&bound))
        })
    }

    fn bound(&mut self, desc: &TypeDesc) -> TypeDesc {
        desc.rewrite(&mut |node| {
            if let TypeDesc::Class {
                witness,
                name,
                level,
                args,
                heritage,
                fields,
            } = node
            {
                return Some(TypeDesc::Class {
                    witness: self.witness_for(*witness),
                    name: name.clone(),
                    level: *level,
                    args: args.iter().map(|arg| self.bound(arg)).collect(),
                    heritage: heritage
                        .iter()
                        .map(|binding| Binding {
                            owner: binding.owner,
                            args: binding.args.iter().map(|arg| self.bound(arg)).collect(),
                        })
                        .collect(),
                    fields: fields.clone(),
                });
            }
            if let TypeDesc::Enum {
                witness,
                name,
                args,
            } = node
            {
                return Some(TypeDesc::Enum {
                    witness: self.witness_for(*witness),
                    name: name.clone(),
                    args: args.iter().map(|arg| self.bound(arg)).collect(),
                });
            }
            None
        })
    }

    fn witness_for(&mut self, class_id: u32) -> u32 {
        let class = self
            .heap
            .class_value(class_id)
            .unwrap_or_else(VmValue::null);
        self.witnesses.push(class);
        (self.witnesses.len() - 1) as u32
    }
}

struct Canon<'a> {
    heap: &'a Heap,
    witnesses: &'a [VmValue],
    receiver: u32,
    token: u32,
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

    fn bound(&self, owner: u32, index: u32, name: &str) -> TypeDesc {
        let unbound = || TypeDesc::Param {
            owner,
            index,
            name: name.to_string(),
        };
        let source = if vn_core::type_desc::is_function_scope(owner) {
            self.token
        } else {
            self.receiver
        };
        let Some(TypeDesc::Instance(bindings)) = self.heap.type_desc(source) else {
            return unbound();
        };
        bindings
            .into_iter()
            .find(|binding| binding.owner == owner)
            .and_then(|binding| binding.args.into_iter().nth(index as usize))
            .unwrap_or_else(unbound)
    }

    fn all(&self, descs: &[TypeDesc], scope: Option<&Scope>, depth: u32) -> Vec<TypeDesc> {
        descs.iter().map(|d| self.of(d, scope, depth)).collect()
    }

    fn boxed(&self, desc: &TypeDesc, scope: Option<&Scope>, depth: u32) -> Box<TypeDesc> {
        Box::new(self.of(desc, scope, depth))
    }

    fn of(&self, desc: &TypeDesc, scope: Option<&Scope>, depth: u32) -> TypeDesc {
        match desc {
            TypeDesc::Class {
                witness,
                name,
                level,
                args,
                heritage,
                fields,
            } => TypeDesc::Class {
                witness: self.class_identity(*witness),
                name: name.clone(),
                level: *level,
                args: self.all(args, scope, depth),
                heritage: heritage
                    .iter()
                    .map(|binding| Binding {
                        owner: binding.owner,
                        args: self.all(&binding.args, scope, depth),
                    })
                    .collect(),
                fields: fields
                    .iter()
                    .map(|field| FieldDesc {
                        name: field.name.clone(),
                        ty: self.of(&field.ty, scope, depth + 1),
                        optional: field.optional,
                        readonly: field.readonly,
                    })
                    .collect(),
            },
            TypeDesc::Enum {
                witness,
                name,
                args,
            } => TypeDesc::Enum {
                witness: self.class_identity(*witness),
                name: name.clone(),
                args: self.all(args, scope, depth),
            },
            TypeDesc::Array(el) => TypeDesc::Array(self.boxed(el, scope, depth)),
            TypeDesc::Callable { params, ret } => TypeDesc::Callable {
                params: self.boxed(params, scope, depth),
                ret: self.boxed(ret, scope, depth),
            },
            TypeDesc::Handle { kind, element } => TypeDesc::Handle {
                kind: *kind,
                element: self.boxed(element, scope, depth),
            },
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
                    None => desc.clone(),
                }
            }
            TypeDesc::Param { owner, index, name } => self.bound(*owner, *index, name),
            TypeDesc::Instance(bindings) => TypeDesc::Instance(
                bindings
                    .iter()
                    .map(|binding| Binding {
                        owner: binding.owner,
                        args: self.all(&binding.args, scope, depth),
                    })
                    .collect(),
            ),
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
            | TypeDesc::Kind(_)
            | TypeDesc::Interface { .. }
            | TypeDesc::Null => desc.clone(),
        }
    }
}
