mod composite;
mod order;

use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;
use composite::{composite_eq, is_value_instance};
pub use order::{gt_heap, gte_heap, logical_not, lt_heap, lte_heap, neq};

#[inline(always)]
pub fn eq(a: VmValue, b: VmValue, heap: &Heap) -> bool {
    if heap.is_int(a) && heap.is_int(b) {
        return heap.as_int(a) == heap.as_int(b);
    }
    if a.is_f64() && b.is_f64() {
        return a.as_f64() == b.as_f64();
    }
    if a.is_bool() && b.is_bool() {
        return a.as_bool() == b.as_bool();
    }
    if a.is_null() && b.is_null() {
        return true;
    }
    if a.is_null() || b.is_null() {
        return false;
    }
    if a.is_u64() || b.is_u64() {
        return match (a.integral(), b.integral()) {
            (Some(x), Some(y)) => x == y,
            (Some(x), None) => b.is_f64() && x as f64 == b.as_f64(),
            (None, Some(y)) => a.is_f64() && a.as_f64() == y as f64,
            (None, None) => false,
        };
    }
    if a.is_char() || b.is_char() {
        return a.bits_eq(b);
    }
    if heap.is_int(a) && b.is_f64() {
        return (heap.as_int(a) as f64) == b.as_f64();
    }
    if a.is_f64() && heap.is_int(b) {
        return a.as_f64() == (heap.as_int(b) as f64);
    }

    if a.is_sso() && b.is_sso() {
        return a.bits_eq(b);
    }

    if a.is_sso() && b.is_heap() {
        if let Some(HeapObj::Str(s)) = heap.get(b.as_heap()) {
            if s.byte_len() != a.sso_len() {
                return false;
            }
            return a.sso_eq_bytes(s.as_str().as_bytes());
        }
        return false;
    }
    if b.is_sso() && a.is_heap() {
        if let Some(HeapObj::Str(s)) = heap.get(a.as_heap()) {
            if s.byte_len() != b.sso_len() {
                return false;
            }
            return b.sso_eq_bytes(s.as_str().as_bytes());
        }
        return false;
    }
    if a.is_heap() && b.is_heap() {
        let ai = a.as_heap();
        let bi = b.as_heap();
        if ai == bi {
            return true;
        }
        if is_value_instance(a, heap) && is_value_instance(b, heap) {
            return composite_eq(a, b, heap);
        }
        let (Some(x), Some(y)) = (heap.get(ai), heap.get(bi)) else {
            return false;
        };
        return match x {
            HeapObj::Str(sa) => matches!(y, HeapObj::Str(sb)
                if sa.byte_len() == sb.byte_len() && sa.as_str() == sb.as_str()),
            HeapObj::BigInt(p) => matches!(y, HeapObj::BigInt(q) if p == q),
            HeapObj::Decimal(p) => matches!(y, HeapObj::Decimal(q) if p == q),
            HeapObj::EnumVariant(_) | HeapObj::Object(_) | HeapObj::Tuple(_) => {
                std::mem::discriminant(x) == std::mem::discriminant(y) && composite_eq(a, b, heap)
            }
            HeapObj::Array(_)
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
            | HeapObj::Upvalue(_) => false,
        };
    }

    if a.is_heap() && heap.is_int(b) {
        match heap.get(a.as_heap()) {
            Some(HeapObj::BigInt(av)) => {
                let rhs = num_bigint::BigInt::from(heap.as_int(b));
                return **av == rhs;
            }
            Some(HeapObj::Decimal(da)) => {
                let rhs = bigdecimal::BigDecimal::from(heap.as_int(b));
                return **da == rhs;
            }
            Some(
                HeapObj::EnumVariant(_)
                | HeapObj::Str(_)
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
                | HeapObj::Generator(_)
                | HeapObj::Spread(_)
                | HeapObj::Upvalue(_),
            )
            | None => return false,
        }
    }
    if heap.is_int(a) && b.is_heap() {
        match heap.get(b.as_heap()) {
            Some(HeapObj::BigInt(bv)) => {
                let lhs = num_bigint::BigInt::from(heap.as_int(a));
                return **bv == lhs;
            }
            Some(HeapObj::Decimal(db)) => {
                let lhs = bigdecimal::BigDecimal::from(heap.as_int(a));
                return lhs == **db;
            }
            Some(HeapObj::EnumVariant(_)) => return false,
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
                | HeapObj::Generator(_)
                | HeapObj::Spread(_)
                | HeapObj::Upvalue(_),
            )
            | None => return false,
        }
    }
    false
}
