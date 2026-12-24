use super::*;

pub(crate) fn build_with_shape_slice(
    shape: vn_types::ShapeRef,
    vals: &[VmValue],
    heap: &mut Heap,
) -> VmValue {
    heap.alloc_object_with_shape_slice(shape, vals)
}
