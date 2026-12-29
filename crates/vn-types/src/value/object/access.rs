use super::*;

impl ObjData<[Cell<VmValue>]> {
    #[inline(always)]
    pub fn shape(&self) -> ShapeRef {
        self.shape.get()
    }

    #[inline]
    pub fn set_shape(&self, shape: ShapeRef) {
        self.shape.set(shape);
    }

    #[inline(always)]
    pub fn inline_len(&self) -> usize {
        self.inline_len as usize
    }

    #[inline(always)]
    pub fn inline_slice(&self) -> &[Cell<VmValue>] {
        &self.values
    }

    #[inline(always)]
    pub fn own_fields(&self) -> &[VmValue] {
        let fields = std::ptr::from_ref(&self.values) as *const [VmValue];
        unsafe { &*fields }
    }

    #[inline(always)]
    pub fn field_at(&self, slot: usize) -> Option<VmValue> {
        self.values.get(slot).map(Cell::get)
    }

    #[inline(always)]
    pub fn set_field_at(&self, slot: usize, value: VmValue) -> bool {
        self.values.get(slot).map(|held| held.set(value)).is_some()
    }

    #[inline]
    pub fn for_each_field(&self, mut f: impl FnMut(usize, VmValue)) {
        for (i, c) in self.values.iter().enumerate() {
            f(i, c.get());
        }
    }
}
