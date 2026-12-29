use super::*;

pub(crate) fn identity(heap: &Heap, desc: &'static TypeDesc, scope: Option<&Scope>) -> u32 {
    if let Some(known) = heap.identity_of(desc) {
        return known;
    }
    let canonical = canonical(heap, desc, scope);
    let type_id = if canonical.is_closed() {
        heap.intern_type(canonical)
    } else {
        0
    };
    heap.remember_identity(desc, type_id);
    type_id
}

pub(crate) fn canonical(heap: &Heap, desc: &TypeDesc, scope: Option<&Scope>) -> TypeDesc {
    Canon {
        heap,
        receiver: 0,
        token: 0,
    }
    .of(desc, scope, 0)
}

pub(super) fn born_in(
    heap: &Heap,
    desc: VmValue,
    sources: [VmValue; 2],
) -> Result<u32, vn_types::NativeError> {
    let [receiver, token] = sources;
    let receiver = heap.heap_ref(receiver).map_or(0, |at| heap.type_id(at));
    let token = token.token_type().unwrap_or(0);
    let context = [
        VmValue::from_int(i64::from(receiver)),
        VmValue::from_int(i64::from(token)),
    ];
    let text = heap.str_repr_borrowed(desc);
    if let Some(birth) = heap.birth(&text, &context) {
        return Ok(birth.type_id);
    }
    let parsed = parse_descriptor(&text)?;
    let declared = if let TypeDesc::Nullable(inner) = parsed {
        inner
    } else {
        parsed
    };
    let canonical = Canon {
        heap,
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
    heap.remember_birth(&text, &context, birth);
    Ok(type_id)
}

pub(super) struct Canon<'a> {
    heap: &'a Heap,
    receiver: u32,
    token: u32,
}

impl Canon<'_> {
    pub(super) fn class_identity(&self, class: &ClassRef, name: &str) -> ClassRef {
        ClassRef::Id(class_id(self.heap, class, name).unwrap_or(u32::MAX))
    }

    pub(super) fn bound(&self, owner: u32, index: u32, name: &str) -> TypeDesc {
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
        let source = self.heap.type_desc(source);
        let Some(TypeDesc::Instance(bindings)) = source.as_deref() else {
            return unbound();
        };
        bindings
            .iter()
            .find(|binding| binding.owner == owner)
            .and_then(|binding| binding.args.get(index as usize).cloned())
            .unwrap_or_else(unbound)
    }

    pub(super) fn all(
        &self,
        descs: &[TypeDesc],
        scope: Option<&Scope>,
        depth: u32,
    ) -> Vec<TypeDesc> {
        descs.iter().map(|d| self.of(d, scope, depth)).collect()
    }

    pub(super) fn boxed(
        &self,
        desc: &TypeDesc,
        scope: Option<&Scope>,
        depth: u32,
    ) -> Box<TypeDesc> {
        Box::new(self.of(desc, scope, depth))
    }

    pub(super) fn of(&self, desc: &TypeDesc, scope: Option<&Scope>, depth: u32) -> TypeDesc {
        match desc {
            TypeDesc::Class {
                class,
                name,
                level,
                args,
                heritage,
                fields,
            } => TypeDesc::Class {
                class: self.class_identity(class, name),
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
                class,
                name,
                plain,
                args,
            } => TypeDesc::Enum {
                plain: *plain,
                class: self.class_identity(class, name),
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
