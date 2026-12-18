use super::*;

#[derive(Clone, Copy)]
pub struct InstanceRef(pub(super) ptr::NonNull<InstanceData>);

impl InstanceRef {
    #[inline(always)]
    pub fn read(&self) -> &InstanceData {
        unsafe { self.0.as_ref() }
    }

    /// Rebuilds the reference from a cell payload pointer. The caller guarantees
    /// the cell is live, of instance class, and holds a valid `InstanceData`.
    pub unsafe fn from_data_ptr(data: *mut u8) -> Self {
        unsafe {
            let payload_size = (data.add(4) as *const u32).read();
            let inst =
                ptr::slice_from_raw_parts_mut(data, payload_size as usize) as *mut InstanceData;
            Self(ptr::NonNull::new_unchecked(inst))
        }
    }
}

impl std::ops::Deref for InstanceRef {
    type Target = InstanceData;
    #[inline(always)]
    fn deref(&self) -> &InstanceData {
        unsafe { self.0.as_ref() }
    }
}

impl std::fmt::Debug for InstanceRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "InstanceRef(class_id={}, size={})",
            self.class_id, self.payload_size
        )
    }
}

impl PartialEq for InstanceRef {
    #[inline(always)]
    fn eq(&self, other: &Self) -> bool {
        ptr::addr_eq(self.0.as_ptr(), other.0.as_ptr())
    }
}

impl std::hash::Hash for InstanceRef {
    #[inline(always)]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.0.as_ptr() as *const u8).hash(state);
    }
}
