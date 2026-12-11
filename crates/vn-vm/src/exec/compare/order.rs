use super::eq;
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;

#[inline(always)]
pub fn neq(a: VmValue, b: VmValue, heap: &Heap) -> bool {
    !eq(a, b, heap)
}

fn text_bytes<'a>(
    v: VmValue,
    heap: &'a Heap,
    buf: &'a mut [u8; vn_types::vm_value::SSO_MAX_LEN],
) -> Option<&'a [u8]> {
    if v.is_sso() {
        return Some(v.sso_as_str(buf).as_bytes());
    }
    if let Some(c) = v.as_char() {
        let (head, _) = buf.split_at_mut(4);
        return Some(c.encode_utf8(head).as_bytes());
    }
    if !v.is_heap() {
        return None;
    }
    match heap.get(v.as_heap()) {
        Some(HeapObj::Str(s)) => Some(s.as_str().as_bytes()),
        Some(
            HeapObj::Array(_)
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
            | HeapObj::Generator(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_)
            | HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::EnumVariant(_),
        )
        | None => None,
    }
}

fn text_order(a: VmValue, b: VmValue, heap: &Heap) -> Option<std::cmp::Ordering> {
    let (mut left, mut right) = (
        [0u8; vn_types::vm_value::SSO_MAX_LEN],
        [0u8; vn_types::vm_value::SSO_MAX_LEN],
    );
    let left = text_bytes(a, heap, &mut left)?;
    let right = text_bytes(b, heap, &mut right)?;
    Some(left.cmp(right))
}

pub fn lt_heap(a: VmValue, b: VmValue, heap: &Heap) -> bool {
    if heap.is_int(a) && heap.is_int(b) {
        return heap.as_int(a) < heap.as_int(b);
    }
    if let (Some(x), Some(y)) = (a.integral(), b.integral()) {
        return x < y;
    }
    if let Some(order) = text_order(a, b, heap) {
        return order == std::cmp::Ordering::Less;
    }
    if a.is_f64() && b.is_f64() {
        return a.as_f64() < b.as_f64();
    }
    if heap.is_int(a) && b.is_f64() {
        return (heap.as_int(a) as f64) < b.as_f64();
    }
    if a.is_f64() && heap.is_int(b) {
        return a.as_f64() < (heap.as_int(b) as f64);
    }
    if a.is_heap() && b.is_heap() {
        let ai = a.as_heap();
        let bi = b.as_heap();
        if let (Some(HeapObj::BigInt(ba)), Some(HeapObj::BigInt(bb))) = (heap.get(ai), heap.get(bi))
        {
            return ba < bb;
        }
        if let (Some(HeapObj::Decimal(da)), Some(HeapObj::Decimal(db))) =
            (heap.get(ai), heap.get(bi))
        {
            return da < db;
        }
    }
    if a.is_heap()
        && heap.is_int(b)
        && let Some(HeapObj::Decimal(da)) = heap.get(a.as_heap())
    {
        let rhs = bigdecimal::BigDecimal::from(heap.as_int(b));
        return **da < rhs;
    }
    if heap.is_int(a)
        && b.is_heap()
        && let Some(HeapObj::Decimal(db)) = heap.get(b.as_heap())
    {
        let lhs = bigdecimal::BigDecimal::from(heap.as_int(a));
        return lhs < **db;
    }
    heap.to_f64_val(a) < heap.to_f64_val(b)
}

pub fn lte_heap(a: VmValue, b: VmValue, heap: &Heap) -> bool {
    if let (Some(x), Some(y)) = (a.integral(), b.integral()) {
        return x <= y;
    }
    !gt_heap(a, b, heap)
}

pub fn gt_heap(a: VmValue, b: VmValue, heap: &Heap) -> bool {
    lt_heap(b, a, heap)
}

pub fn gte_heap(a: VmValue, b: VmValue, heap: &Heap) -> bool {
    if let (Some(x), Some(y)) = (a.integral(), b.integral()) {
        return x >= y;
    }
    !lt_heap(a, b, heap)
}

#[inline(always)]
pub fn logical_not(a: VmValue) -> VmValue {
    VmValue::from_bool(!a.as_bool())
}
