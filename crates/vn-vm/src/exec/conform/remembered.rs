use super::*;
use vn_types::ClassObj;

pub(crate) fn fits_token(
    heap: &Heap,
    stack_floor: u64,
    value: VmValue,
    token: VmValue,
) -> Result<bool, NativeError> {
    let wanted = token.token_type().unwrap_or(0);
    let desc = heap
        .spelled_type(wanted)
        .ok_or_else(|| mismatch("fits: this heap never spelled that type".to_string()))?;
    let held = decided_by_its_seal(heap, value);
    let outcome = fit(heap, stack_floor, value, desc).is_some();
    if let Some((class_id, type_id)) = held
        && !crate::frame::native_stack_low(stack_floor)
        && [type_id, wanted]
            .into_iter()
            .all(|id| names_only_finished_classes(heap, id))
    {
        heap.type_answers
            .remember(class_id, type_id, wanted, outcome);
    }
    Ok(outcome)
}

fn decided_by_its_seal(heap: &Heap, value: VmValue) -> Option<(u32, u32)> {
    let at = heap.heap_ref(value)?;
    let type_id = Some(heap.type_id(at)).filter(|id| !matches!(*id, 0 | UNPROVABLE))?;
    if let Some(instance) = heap.instance(at) {
        return is_finished(instance.class_id).then_some((instance.class_id, type_id));
    }
    if let Some(variant) = heap.variant(at) {
        return is_finished(variant.class_id).then_some((variant.class_id, type_id));
    }
    match heap.get(at)? {
        HeapObj::Array(_)
        | HeapObj::Map(_)
        | HeapObj::Set(_)
        | HeapObj::VmClosure(_)
        | HeapObj::NativeFn(..)
        | HeapObj::BoundMethod(_)
        | HeapObj::Task(_)
        | HeapObj::TaskHandle(_)
        | HeapObj::Range(_)
        | HeapObj::Generator(_) => Some((0, type_id)),
        HeapObj::Str(..)
        | HeapObj::Tuple(_)
        | HeapObj::Object(_)
        | HeapObj::Buffer(_)
        | HeapObj::Module(_)
        | HeapObj::FrozenModule(_)
        | HeapObj::Class(_)
        | HeapObj::BigInt(_)
        | HeapObj::Decimal(_)
        | HeapObj::Spread(_)
        | HeapObj::Upvalue(_) => None,
    }
}

fn is_finished(class_id: u32) -> bool {
    ClassObj::find_by_id(class_id).is_some_and(|class| class.is_frozen())
}

fn names_only_finished_classes(heap: &Heap, type_id: u32) -> bool {
    let Some(desc) = heap.type_desc(type_id) else {
        return false;
    };
    let mut finished = true;
    desc.rewrite(&mut |node| {
        if let TypeDesc::Class { class, .. } | TypeDesc::Enum { class, .. } = node {
            finished &= class.id().is_some_and(is_finished);
        }
        None
    });
    finished
}
