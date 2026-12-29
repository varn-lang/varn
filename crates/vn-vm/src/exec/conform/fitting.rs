use super::*;

pub(super) fn fit_in(
    cx: &Cx,
    v: VmValue,
    desc: &'static TypeDesc,
    scope: Option<&Scope>,
) -> Option<()> {
    if crate::frame::native_stack_low(cx.stack_floor) {
        return None;
    }
    let heap = cx.heap;
    match desc {
        TypeDesc::Any | TypeDesc::Param { .. } => Some(()),
        TypeDesc::Instance(_) => None,
        TypeDesc::Literal(value) => exact(match value {
            vn_core::TypeLiteral::Int(n) => v.is_int() && v.as_int() == *n,
            vn_core::TypeLiteral::Bool(b) => v.is_bool() && v.as_bool() == *b,
            vn_core::TypeLiteral::Char(c) => v.as_char() == Some(*c),
            vn_core::TypeLiteral::Str(s) => {
                heap.is_string(v) && heap.str_repr_borrowed(v).as_ref() == s
            }
        }),
        TypeDesc::Num(kind) => exact(num_is(cx, v, *kind)),
        TypeDesc::Unique { base, .. } => match crate::exec::reified::held_type(heap, v) {
            0 => {
                if cx.trust != Trust::Static {
                    return None;
                }
                fit_in(cx, v, base, scope)
            }
            id => exact(
                heap.type_desc(id)
                    .is_some_and(|stamped| stamped.equivalent(desc)),
            ),
        },
        TypeDesc::Bool => exact(v.is_bool()),
        TypeDesc::Str => exact(heap.is_string(v)),
        TypeDesc::Char => exact(kind_is(heap, v, RuntimeKind::Char)),
        TypeDesc::Bytes => exact(kind_is(heap, v, RuntimeKind::Bytes)),
        TypeDesc::Decimal => exact(kind_is(heap, v, RuntimeKind::Decimal)),
        TypeDesc::BigInt => exact(kind_is(heap, v, RuntimeKind::BigInt)),
        TypeDesc::Kind(kind) => exact(kind_is(heap, v, *kind)),
        TypeDesc::Callable { .. } => {
            if kind_is(heap, v, RuntimeKind::Class) {
                return Some(());
            }
            if !kind_is(heap, v, RuntimeKind::Function) {
                return None;
            }
            cx.sealed(v, desc, scope)
        }
        TypeDesc::Handle { kind, .. } => {
            if !kind_is(heap, v, *kind) {
                return None;
            }
            cx.sealed(v, desc, scope)
        }
        TypeDesc::Array(el) => {
            if !v.is_heap() {
                return None;
            }
            let Some(HeapObj::Array(arr)) = heap.get(v.as_heap()) else {
                return None;
            };
            cx.view(v.as_heap(), desc, scope, || {
                fit_elements(cx, arr, el, scope)
            })
        }
        TypeDesc::Tuple(els) => {
            if !v.is_heap() {
                return None;
            }
            let Some(HeapObj::Tuple(arr)) = heap.get(v.as_heap()) else {
                return None;
            };
            if arr.len() != els.len() {
                return None;
            }
            for (i, el) in els.iter().enumerate() {
                fit_in(cx, arr.get_vm(i)?, el, scope)?;
            }
            Some(())
        }
        TypeDesc::Map(key, val) => {
            let map = heap.map_of(v)?;
            cx.view(v.as_heap(), desc, scope, || {
                map.read().iter().all(|(k, x)| {
                    fit_in(cx, k.0, key, scope).is_some() && fit_in(cx, *x, val, scope).is_some()
                })
            })
        }
        TypeDesc::Set(el) => {
            let set = heap.set_of(v)?;
            cx.view(v.as_heap(), desc, scope, || {
                set.read()
                    .iter()
                    .all(|k| fit_in(cx, k.0, el, scope).is_some())
            })
        }
        TypeDesc::Class {
            class,
            name,
            level,
            args,
            ..
        } => {
            let class_id = crate::exec::reified::class_id(heap, class, name)?;
            let class = vn_types::ClassObj::find_by_id(class_id)?;
            if !class_test(v, &class, heap) {
                return None;
            }
            exact(carries_arguments(cx, v, class_id, *level, args, scope))
        }
        TypeDesc::Enum {
            class, name, args, ..
        } => {
            heap.enum_view(v)?;
            let class_id = crate::exec::reified::class_id(heap, class, name)?;
            let named = vn_types::ClassObj::find_by_id(class_id)
                .is_some_and(|class| class_test(v, &class, heap));
            exact(named && carries_arguments(cx, v, class_id, 0, args, scope))
        }
        TypeDesc::Nullable(inner) => {
            if v.is_null() {
                Some(())
            } else {
                fit_in(cx, v, inner, scope)
            }
        }
        TypeDesc::Null => exact(v.is_null()),
        TypeDesc::Union(alternatives) => {
            let inner = Scope {
                desc,
                parent: scope,
            };
            alternatives.iter().find_map(|alternative| {
                let proven = cx.views.borrow().len();
                let outcome = fit_in(cx, v, alternative, Some(&inner));
                if outcome.is_none() {
                    cx.views.borrow_mut().truncate(proven);
                }
                outcome
            })
        }
        TypeDesc::Args { fixed, rest } => {
            if !v.is_heap() {
                return Some(());
            }
            let Some(HeapObj::Array(arr) | HeapObj::Tuple(arr)) = heap.get(v.as_heap()) else {
                return Some(());
            };
            for i in 0..arr.len() {
                let Some(expected) = fixed.get(i).or(rest.as_deref()) else {
                    break;
                };
                fit_in(cx, arr.get_vm(i)?, expected, scope)?;
            }
            Some(())
        }
        TypeDesc::Object(fields) => {
            if !v.is_heap() {
                return None;
            }
            let Some(HeapObj::Object(obj)) = heap.get(v.as_heap()) else {
                return None;
            };
            let obj = obj.borrow();
            let inner = Scope {
                desc,
                parent: scope,
            };
            let scope = Some(&inner);
            if crate::exec::decode::aligned_with(
                &obj.shape(),
                fields,
                desc as *const TypeDesc as usize,
            ) {
                for (position, field) in fields.iter().enumerate() {
                    let slot = obj.shape().slot_at(position);
                    let Some(x) = obj.field_at(slot).filter(|x| !x.is_null()) else {
                        if field.optional
                            || matches!(field.ty, TypeDesc::Nullable(_) | TypeDesc::Any)
                        {
                            continue;
                        }
                        return None;
                    };
                    fit_in(cx, x, &field.ty, scope)?;
                }
                return Some(());
            }
            for field in fields {
                let x = obj.get_field(&field.name)?;
                if x.is_null() {
                    if field.optional || matches!(field.ty, TypeDesc::Nullable(_) | TypeDesc::Any) {
                        continue;
                    }
                    return None;
                }
                fit_in(cx, x, &field.ty, scope)?;
            }
            exact(fields.len() == obj.shape().property_names.len())
        }
        TypeDesc::Interface { key, .. } => exact(declares_interface(heap, v, key)),
        TypeDesc::Enclosing { up, .. } => {
            let mut target = scope?;
            for _ in 0..*up {
                target = target.parent?;
            }
            let key = (v.raw_payload(), target.desc as *const TypeDesc);
            if v.is_heap() {
                if cx.visiting.borrow().contains(&key) {
                    return Some(());
                }
                cx.visiting.borrow_mut().push(key);
            }
            let outcome = fit_in(cx, v, target.desc, target.parent);
            if v.is_heap() {
                cx.visiting.borrow_mut().pop();
            }
            outcome
        }
    }
}

pub(super) fn carries_arguments(
    cx: &Cx,
    v: VmValue,
    class: u32,
    level: u32,
    wanted: &[TypeDesc],
    scope: Option<&Scope>,
) -> bool {
    if wanted.is_empty() {
        return true;
    }
    if !wanted.iter().all(TypeDesc::is_closed) {
        return false;
    }
    let sealed = match cx.heap.heap_ref(v) {
        Some(at) => cx.heap.type_id(at),
        None => v.type_bits(),
    };
    let sealed = cx.heap.type_desc(sealed);
    let Some(TypeDesc::Instance(bindings)) = sealed.as_deref() else {
        return false;
    };
    let Some(held) = bindings.iter().find(|binding| binding.owner == level) else {
        return false;
    };
    let wanted: Vec<TypeDesc> = wanted
        .iter()
        .map(|arg| crate::exec::reified::canonical(cx.heap, arg, scope))
        .collect();
    crate::exec::subtype::arguments_fit(class, &held.args, &wanted)
}

pub(super) fn fit_elements(
    cx: &Cx,
    arr: &VmArray,
    el: &'static TypeDesc,
    scope: Option<&Scope>,
) -> bool {
    let storage = arr.repr().storage();
    let unboxed_fits = match storage {
        ArrayStorage::Int
        | ArrayStorage::Float
        | ArrayStorage::I8
        | ArrayStorage::U8
        | ArrayStorage::I16
        | ArrayStorage::U16
        | ArrayStorage::I32
        | ArrayStorage::U32
        | ArrayStorage::F32
        | ArrayStorage::U64 => {
            matches!(el, TypeDesc::Num(kind) if ArrayStorage::of_num(*kind) == storage)
        }
        ArrayStorage::Char => matches!(el, TypeDesc::Char),
        ArrayStorage::Bool => matches!(el, TypeDesc::Bool),
        ArrayStorage::Ref | ArrayStorage::Boxed => false,
    };
    if unboxed_fits || el.is_any() {
        return true;
    }
    for i in 0..arr.len() {
        let Some(x) = arr.get_vm(i) else {
            return false;
        };
        if fit_in(cx, x, el, scope).is_none() {
            return false;
        }
    }
    true
}
