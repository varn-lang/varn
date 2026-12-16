mod predicates;
mod walk;

use crate::exec::value_views::ObjectLayout;
use crate::heap::Heap;
use crate::value::VmValue;
use std::sync::Arc;
use vn_core::TypeDesc;

pub(super) struct Scope<'a> {
    pub(super) desc: &'a TypeDesc,
    pub(super) parent: Option<&'a Scope<'a>>,
}

pub(super) fn rebuild(heap: &mut Heap, layout: &ObjectLayout, values: Vec<VmValue>) -> VmValue {
    if layout.shape.class.is_none() {
        heap.alloc_object_with_shape(&layout.shape, values)
    } else {
        heap.alloc_object_pairs(layout.names().iter().map(Arc::clone).zip(values))
    }
}

pub(crate) fn to_u64(heap: &Heap, v: VmValue) -> Option<VmValue> {
    let value = match v.integral() {
        Some(n) => u64::try_from(n).ok(),
        None => heap.bigint_of(v).and_then(|big| u64::try_from(big).ok()),
    };
    value.map(VmValue::from_u64)
}

pub(super) struct ProjectionPlan {
    shape: std::rc::Rc<vn_types::Shape>,
    sources: Vec<(usize, Option<usize>)>,
}

thread_local! {
    static PLANS: std::cell::RefCell<rustc_hash::FxHashMap<(u32, usize), std::rc::Rc<ProjectionPlan>>> =
        std::cell::RefCell::new(rustc_hash::FxHashMap::default());
    static LAST_ALIGNMENT: std::cell::Cell<(u32, usize, bool)> =
        const { std::cell::Cell::new((0, 0, false)) };
}

pub(crate) fn aligned_with(
    shape: &vn_types::Shape,
    fields: &[vn_core::type_desc::FieldDesc],
    desc: usize,
) -> bool {
    let (last_shape, last_desc, last) = LAST_ALIGNMENT.with(std::cell::Cell::get);
    if last_shape == shape.id && last_desc == desc {
        return last;
    }
    let names = shape.ordered_names();
    let aligned = names.len() == fields.len()
        && names
            .iter()
            .zip(fields)
            .all(|(name, field)| field.name == **name);
    LAST_ALIGNMENT.with(|cell| cell.set((shape.id, desc, aligned)));
    aligned
}

pub(super) struct Visiting<'w> {
    seen: Vec<(u64, *const TypeDesc)>,
    pub(super) witnesses: &'w [VmValue],
}

impl Visiting<'_> {
    pub(super) fn contains(&self, key: (u64, *const TypeDesc)) -> bool {
        self.seen.contains(&key)
    }

    pub(super) fn push(&mut self, key: (u64, *const TypeDesc)) {
        self.seen.push(key);
    }

    pub(super) fn pop(&mut self) {
        self.seen.pop();
    }
}

pub(crate) fn project(
    heap: &mut Heap,
    stack_floor: u64,
    value: VmValue,
    desc: &TypeDesc,
    witnesses: &[VmValue],
) -> VmValue {
    let mut visiting = Visiting {
        seen: Vec::new(),
        witnesses,
    };
    walk::walk(heap, stack_floor, value, desc, None, &mut visiting)
}
