use super::eq;
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;

pub(super) fn is_value_instance(v: VmValue, heap: &Heap) -> bool {
    heap.instance(v.as_heap())
        .and_then(|inst| vn_types::ClassObj::find_by_id(inst.class_id))
        .is_some_and(|class| class.layout().is_value)
}

fn expand_instances(
    a: VmValue,
    b: VmValue,
    heap: &Heap,
    pending: &mut Vec<(VmValue, VmValue, bool)>,
) -> Option<bool> {
    let ia = heap.instance(a.as_heap())?;
    let ib = heap.instance(b.as_heap())?;
    if ia.class_id != ib.class_id {
        return Some(false);
    }
    let class = vn_types::ClassObj::find_by_id(ia.class_id)?;
    let layout = class.layout();
    if !layout.is_value {
        return None;
    }
    let null = VmValue::null();
    for field in &layout.fields {
        pending.push((
            ia.read_field(field).unwrap_or(null),
            ib.read_field(field).unwrap_or(null),
            true,
        ));
    }
    Some(true)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Equality {
    Ieee,
    SameValue,
}

pub(super) fn composite_eq(a: VmValue, b: VmValue, heap: &Heap, equality: Equality) -> bool {
    let mut pending = vec![(a, b, false)];
    while let Some((x, y, member)) = pending.pop() {
        match expand(x, y, member, heap, &mut pending) {
            Some(true) => {}
            Some(false) => return false,
            None => {
                let same_nan = equality == Equality::SameValue
                    && x.is_f64()
                    && y.is_f64()
                    && x.as_f64().is_nan()
                    && y.as_f64().is_nan();
                if !same_nan && !eq(x, y, heap) {
                    return false;
                }
            }
        }
    }
    true
}

fn expand(
    a: VmValue,
    b: VmValue,
    member: bool,
    heap: &Heap,
    pending: &mut Vec<(VmValue, VmValue, bool)>,
) -> Option<bool> {
    if !(a.is_heap() && b.is_heap()) {
        return None;
    }
    if let Some(decided) = expand_instances(a, b, heap, pending) {
        return Some(decided);
    }
    let null = VmValue::null();
    let (x, y) = (heap.get(a.as_heap())?, heap.get(b.as_heap())?);
    match x {
        HeapObj::Tuple(x) => {
            let HeapObj::Tuple(y) = y else {
                return None;
            };
            Some(push_elements(x, y, pending, null))
        }
        HeapObj::Object(x) => {
            let HeapObj::Object(y) = y else {
                return None;
            };
            let (x, y) = (x.borrow(), y.borrow());
            let names = x.shape().ordered_names();
            if names.len() != y.shape().ordered_names().len() {
                return Some(false);
            }
            for (name, slot) in x.shape().fields() {
                let (Some(mine), Some(theirs)) = (x.field_at(slot), y.get(name)) else {
                    return Some(false);
                };
                pending.push((mine, theirs, true));
            }
            Some(true)
        }
        HeapObj::Array(x) => {
            let (true, HeapObj::Array(y)) = (member, y) else {
                return None;
            };
            Some(push_elements(x, y, pending, null))
        }
        HeapObj::EnumVariant(x) => {
            let HeapObj::EnumVariant(y) = y else {
                return None;
            };
            let same_enum = match (x.enum_class_id, y.enum_class_id) {
                (Some(p), Some(q)) => p == q,
                (Some(_), None) | (None, Some(_)) | (None, None) => {
                    x.def.enum_name == y.def.enum_name
                }
            };
            if !(same_enum && x.tag() == y.tag() && x.slots.len() == y.slots.len()) {
                return Some(false);
            }
            pending.extend(
                x.slots
                    .iter()
                    .zip(y.slots.iter())
                    .map(|(p, q)| (*p, *q, true)),
            );
            Some(true)
        }
        HeapObj::Str(_)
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
        | HeapObj::BigInt(_)
        | HeapObj::Decimal(_)
        | HeapObj::Generator(_)
        | HeapObj::Spread(_)
        | HeapObj::Upvalue(_) => None,
    }
}

fn push_elements(
    x: &vn_types::VmArray,
    y: &vn_types::VmArray,
    pending: &mut Vec<(VmValue, VmValue, bool)>,
    null: VmValue,
) -> bool {
    if x.len() != y.len() {
        return false;
    }
    for i in 0..x.len() {
        pending.push((
            x.get_vm(i).unwrap_or(null),
            y.get_vm(i).unwrap_or(null),
            true,
        ));
    }
    true
}
