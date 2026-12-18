use super::*;

pub fn bundle_rest_args(
    proto: &FunctionProto,
    arg_count: &mut usize,
    staging: &mut Vec<VmValue>,
    heap: &mut Heap,
) {
    let arity = proto.arity;
    if proto.has_rest {
        let rest_idx = proto.rest_register();
        let mut token = VmValue::null();
        if proto.type_args
            && *arg_count > 0
            && staging.last().is_some_and(|v| v.token_type().is_some())
            && let Some(last) = staging.pop()
        {
            token = last;
            *arg_count -= 1;
        }
        if *arg_count > rest_idx {
            let num_to_bundle = *arg_count - rest_idx;
            let start = staging.len() - num_to_bundle;
            let items: Vec<VmValue> = staging
                .drain(start..)
                .filter(|v| v.token_type().is_none())
                .collect();
            let nv = heap.alloc_array_repr(false, vn_types::vm_value::ArrayRepr::boxed(items));
            staging.push(nv);
        } else {
            for _ in *arg_count..rest_idx {
                staging.push(VmValue::null());
            }
            let nv = heap.alloc_array_repr(false, vn_types::vm_value::ArrayRepr::boxed(Vec::new()));
            staging.push(nv);
        }
        *arg_count = rest_idx + 1;
        if proto.type_args {
            staging.push(token);
            *arg_count += 1;
        }
    } else if *arg_count < arity {
        let mut token = None;
        if proto.type_args
            && staging.last().is_some_and(|v| v.token_type().is_some())
            && let Some(last) = staging.pop()
        {
            token = Some(last);
            *arg_count -= 1;
        }
        let target = arity - usize::from(token.is_some());
        for _ in *arg_count..target {
            staging.push(VmValue::null());
        }
        staging.extend(token);
        *arg_count = arity;
    }
}

pub fn expand_spread_args(
    heap: &mut Heap,
    args: impl IntoIterator<Item = VmValue>,
    out: &mut Vec<VmValue>,
) {
    for nv in args {
        let inner = match heap.heap_ref(nv).and_then(|i| heap.get(i)) {
            Some(HeapObj::Spread(inner)) => *inner,
            Some(
                HeapObj::Str(_)
                | HeapObj::Array(_)
                | HeapObj::Tuple(_)
                | HeapObj::Object(_)
                | HeapObj::Buffer(_)
                | HeapObj::Module(_)
                | HeapObj::FrozenModule(_)
                | HeapObj::VmClosure(_)
                | HeapObj::Class(_)
                | HeapObj::NativeFn(..)
                | HeapObj::BoundMethod(_)
                | HeapObj::Map(_)
                | HeapObj::Set(_)
                | HeapObj::Task(_)
                | HeapObj::TaskHandle(_)
                | HeapObj::Range(_)
                | HeapObj::EnumVariant(_)
                | HeapObj::BigInt(_)
                | HeapObj::Decimal(_)
                | HeapObj::Upvalue(_)
                | HeapObj::Generator(_),
            )
            | None => {
                out.push(nv);
                continue;
            }
        };
        push_spread_elements(heap, inner, out);
    }
}

pub fn push_spread_elements(heap: &mut Heap, inner: VmValue, out: &mut Vec<VmValue>) {
    match heap.heap_ref(inner).and_then(|i| heap.get(i)) {
        Some(HeapObj::Array(arr) | HeapObj::Tuple(arr)) => {
            out.extend((0..arr.len()).filter_map(|i| arr.get_vm(i)));
        }
        Some(HeapObj::Set(s)) => {
            out.extend(s.read().iter().map(|k| k.0));
        }
        Some(HeapObj::Map(m)) => {
            let entries: Vec<(VmValue, VmValue)> =
                m.read().iter().map(|(k, v)| (k.0, *v)).collect();
            for (k, v) in entries {
                out.push(heap.alloc_tuple_vm(vec![k, v]));
            }
        }
        Some(HeapObj::Str(s)) => {
            out.extend(s.as_str().chars().map(VmValue::from_char));
        }
        Some(HeapObj::Range(r)) => {
            let len = r.len().unwrap_or(0);
            for i in 0..len {
                if let Some(raw) = r.nth(i) {
                    match r.elem {
                        vn_types::value::RangeElem::Int => out.push(VmValue::from_int(raw)),
                        vn_types::value::RangeElem::Char => {
                            out.push(VmValue::from_char(vn_types::value::RangeData::char_of(raw)))
                        }
                    }
                }
            }
        }
        Some(HeapObj::Buffer(b)) => {
            out.extend(
                b.as_slice()
                    .iter()
                    .map(|byte| VmValue::from_int(i64::from(*byte))),
            );
        }
        Some(
            HeapObj::Object(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::VmClosure(_)
            | HeapObj::Class(_)
            | HeapObj::NativeFn(..)
            | HeapObj::BoundMethod(_)
            | HeapObj::Task(_)
            | HeapObj::TaskHandle(_)
            | HeapObj::EnumVariant(_)
            | HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::Generator(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_),
        )
        | None => out.push(inner),
    }
}
