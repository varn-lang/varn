use super::shape::{root_shape, ShapeRef};
use super::{ObjRef, RuntimeString};
use crate::vm_value::VmValue;
use std::cell::Cell;
use std::ptr;
use std::sync::Arc;

#[repr(C)]
pub struct ObjData<T: ?Sized = [Cell<VmValue>]> {
    shape: Cell<ShapeRef>,
    inline_len: u32,
    _pad: u32,
    values: T,
}

pub const OBJ_SHAPE_OFF: usize = std::mem::offset_of!(ObjData<[Cell<VmValue>; 0]>, shape);
pub const OBJ_INLINE_LEN_OFF: usize = std::mem::offset_of!(ObjData<[Cell<VmValue>; 0]>, inline_len);
pub const OBJ_VALUES_OFF: usize = std::mem::offset_of!(ObjData<[Cell<VmValue>; 0]>, values);

const HEADER_WORDS: usize = 2;

const WORDS_PER_VALUE: usize = size_of::<Cell<VmValue>>() / size_of::<u64>();

const _: () = {
    assert!(size_of::<Cell<VmValue>>().is_multiple_of(size_of::<u64>()));
    assert!(align_of::<VmValue>() == 8);
    assert!(align_of::<Cell<VmValue>>() == 8);
    assert!(size_of::<Cell<VmValue>>() == size_of::<VmValue>());

    assert!(std::mem::offset_of!(ObjData<[Cell<VmValue>; 0]>, values) == HEADER_WORDS * 8);
    assert!(size_of::<ObjData<[Cell<VmValue>; 0]>>() == HEADER_WORDS * 8);
    assert!(align_of::<ObjData<[Cell<VmValue>; 0]>>() == 8);
};

impl ObjData {
    pub const fn bytes_for(n: usize) -> usize {
        (HEADER_WORDS + n * WORDS_PER_VALUE) * size_of::<u64>()
    }

    /// Writes the shape header plus `n` values into caller-owned writable
    /// `bytes_for(n)` bytes. `values.len() <= n` is checked; the tail stays zeroed.
    pub unsafe fn init_at(at: *mut u8, shape: ShapeRef, n: usize, values: &[VmValue]) -> ObjRef {
        unsafe {
            debug_assert!(values.len() <= n);
            let data = ptr::slice_from_raw_parts_mut(at as *mut Cell<VmValue>, n) as *mut ObjData;
            ptr::write(ptr::addr_of_mut!((*data).shape), Cell::new(shape));
            ptr::write(ptr::addr_of_mut!((*data).inline_len), n as u32);
            ptr::write(ptr::addr_of_mut!((*data)._pad), 0);
            let vals = ptr::addr_of_mut!((*data).values) as *mut Cell<VmValue>;
            ptr::copy_nonoverlapping(values.as_ptr(), vals.cast(), values.len());
            ptr::write_bytes(vals.add(values.len()), 0, n - values.len());
            ObjRef(ptr::NonNull::new_unchecked(data))
        }
    }

    pub fn pairs_layout<K, I>(pairs: I) -> (ShapeRef, Vec<VmValue>)
    where
        K: AsRef<str>,
        I: IntoIterator<Item = (K, VmValue)>,
    {
        let mut shape = root_shape();
        let mut ordered: Vec<VmValue> = Vec::new();
        for (k, v) in pairs {
            match shape
                .ordered_names()
                .iter()
                .position(|known| known.as_ref() == k.as_ref())
            {
                Some(position) => ordered[position] = v,
                None => {
                    shape = shape.transition_str(k.as_ref());
                    ordered.push(v);
                }
            }
        }
        let values = shape.in_slot_order(&ordered, <[_]>::to_vec);
        (shape, values)
    }
}

impl std::fmt::Debug for ObjData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObjData")
            .field("shape", &self.shape())
            .field("inline_len", &self.inline_len())
            .finish()
    }
}

impl PartialEq for ObjData {
    fn eq(&self, other: &Self) -> bool {
        if self.len() != other.len() {
            return false;
        }
        for (k, v) in self.iter() {
            match other.get(&k) {
                Some(ov) if ov == v => {}
                Some(_) | None => return false,
            }
        }
        true
    }
}
impl Eq for ObjData {}

mod access;
mod map_ops;
