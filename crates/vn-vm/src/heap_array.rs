use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;

#[inline(always)]
pub(crate) fn array_len(heap: &Heap, arr: VmValue) -> usize {
    if arr.is_heap()
        && let Some(HeapObj::Array(a) | HeapObj::Tuple(a)) = heap.get(arr.as_heap())
    {
        return a.len();
    }
    0
}

#[inline(always)]
pub(crate) fn array_get(heap: &Heap, arr: VmValue, idx: usize) -> Option<VmValue> {
    if arr.is_heap()
        && let Some(HeapObj::Array(a) | HeapObj::Tuple(a)) = heap.get(arr.as_heap())
    {
        return a.get_vm(idx);
    }
    None
}

#[inline(always)]
pub(crate) fn array_set(heap: &mut Heap, arr: VmValue, idx: usize, val: VmValue) {
    if arr.is_heap() {
        let raw_idx = arr.as_heap();
        if let Some(HeapObj::Array(a)) = heap.get(raw_idx)
            && a.set_vm(idx, val)
        {
            heap.write_barrier(raw_idx, val);
        }
    }
}

#[inline(always)]
pub(crate) fn array_push(heap: &mut Heap, arr: VmValue, val: VmValue) {
    if arr.is_heap() {
        let raw_idx = arr.as_heap();
        if let Some(HeapObj::Array(a)) = heap.get(raw_idx) {
            a.push_vm(val);
            heap.write_barrier(raw_idx, val);
        }
    }
}

#[inline(always)]
pub(crate) fn array_pop(heap: &Heap, arr: VmValue) -> Option<VmValue> {
    if arr.is_heap()
        && let Some(HeapObj::Array(a)) = heap.get(arr.as_heap())
    {
        return a.pop_vm();
    }
    None
}

#[inline(always)]
pub(crate) fn array_for_each(heap: &Heap, arr: VmValue, f: &mut dyn FnMut(VmValue, usize)) {
    if arr.is_heap()
        && let Some(HeapObj::Array(a) | HeapObj::Tuple(a)) = heap.get(arr.as_heap())
    {
        for i in 0..a.len() {
            f(a.get_vm(i).unwrap(), i);
        }
    }
}

pub(crate) fn array_index_of(
    heap: &Heap,
    arr: VmValue,
    needle: VmValue,
    from_end: bool,
) -> Option<usize> {
    use vn_types::vm_value::Found;
    if !arr.is_heap() {
        return None;
    }
    let Some(HeapObj::Array(items) | HeapObj::Tuple(items)) = heap.get(arr.as_heap()) else {
        return None;
    };
    match items.find(needle, from_end) {
        Found::At(at) => return Some(at),
        Found::Absent => return None,
        Found::Unsupported => {}
    }
    let matches = |&at: &usize| {
        items
            .get_vm(at)
            .is_some_and(|item| crate::exec::compare::same_value(item, needle, heap))
    };
    let mut positions = 0..items.len();
    if from_end {
        positions.rev().find(matches)
    } else {
        positions.find(matches)
    }
}

pub(crate) fn array_fill_range(
    heap: &Heap,
    arr: VmValue,
    value: VmValue,
    start: usize,
    end: usize,
) -> bool {
    if arr.is_heap()
        && let Some(HeapObj::Array(a)) = heap.get(arr.as_heap())
    {
        return a.fill_range(value, start, end);
    }
    false
}

pub(crate) fn array_reverse(heap: &Heap, arr: VmValue) -> bool {
    if arr.is_heap()
        && let Some(HeapObj::Array(a)) = heap.get(arr.as_heap())
    {
        return a.reverse_in_place();
    }
    false
}

pub(crate) fn array_slice(heap: &mut Heap, arr: VmValue, start: usize, end: usize) -> VmValue {
    if arr.is_heap()
        && let Some(&(HeapObj::Array(a) | HeapObj::Tuple(a))) = heap.get(arr.as_heap())
    {
        let end = end.min(a.len());
        return heap.alloc_array_copy_vm(a, start.min(end)..end);
    }
    heap.alloc_array_inferred_vm(Vec::new())
}

pub(crate) fn array_append(heap: &mut Heap, into: VmValue, from: VmValue, spare: usize) -> bool {
    if !into.is_heap() || !from.is_heap() {
        return false;
    }
    let at = into.as_heap();
    let (Some(&HeapObj::Array(target)), Some(&(HeapObj::Array(source) | HeapObj::Tuple(source)))) =
        (heap.get(at), heap.get(from.as_heap()))
    else {
        return false;
    };
    let before = target.len();
    if !target.append(&source, spare) {
        return false;
    }
    if target.holds_references() {
        for added in (before..target.len()).filter_map(|i| target.get_vm(i)) {
            heap.write_barrier(at, added);
        }
    }
    true
}

pub(crate) fn array_reserve(heap: &Heap, arr: VmValue, additional: usize) {
    if arr.is_heap()
        && let Some(HeapObj::Array(a)) = heap.get(arr.as_heap())
    {
        a.reserve(additional);
    }
}

pub(crate) fn array_sort_natural(heap: &Heap, arr: VmValue) -> bool {
    if arr.is_heap()
        && let Some(HeapObj::Array(a)) = heap.get(arr.as_heap())
    {
        return a.sort_natural();
    }
    false
}
