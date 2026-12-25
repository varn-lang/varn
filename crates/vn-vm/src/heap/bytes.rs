use super::cells::CellSpace;
use super::obj::HeapObj;
use vn_types::HeapRef;

#[inline(always)]
pub(crate) fn external_bytes(cells: &CellSpace, r: HeapRef) -> u64 {
    if cells.body_of(r) != vn_types::cell::CellBody::Object {
        return 0;
    }
    held_by(cells.get(r))
}

#[inline(always)]
pub(crate) fn held_by(obj: &HeapObj) -> u64 {
    match obj {
        HeapObj::Str(_, s) => s.external_bytes(),
        HeapObj::Array(a) | HeapObj::Tuple(a) => a.repr().heap_bytes(),
        HeapObj::Object(o) => o.borrow().heap_bytes(),
        HeapObj::Buffer(b) => b.heap_bytes(),
        HeapObj::Map(m) => m.read().heap_bytes(),
        HeapObj::Set(s) => s.read().heap_bytes(),
        HeapObj::Module(_)
        | HeapObj::FrozenModule(_)
        | HeapObj::VmClosure(_)
        | HeapObj::Class(_)
        | HeapObj::NativeFn(..)
        | HeapObj::BoundMethod(_)
        | HeapObj::Task(_)
        | HeapObj::TaskHandle(_)
        | HeapObj::Range(_)
        | HeapObj::BigInt(_)
        | HeapObj::Decimal(_)
        | HeapObj::Generator(_)
        | HeapObj::Spread(_)
        | HeapObj::Upvalue(_) => 0,
    }
}
