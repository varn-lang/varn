use crate::vm_value::VmValue;
use std::cell::UnsafeCell;
use std::ptr;
use std::sync::{Arc, LazyLock, Mutex};

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct VariantDef {
    pub enum_name: Arc<str>,
    pub variant_name: Arc<str>,
    pub tag: i64,
    pub shared: usize,
    pub plain: bool,
    pub fields: Vec<Arc<str>>,
}

pub const VARIANT_DEF_TAG_OFF: usize = std::mem::offset_of!(VariantDef, tag);

static DEFINITIONS: LazyLock<Mutex<rustc_hash::FxHashSet<&'static VariantDef>>> =
    LazyLock::new(Mutex::default);

impl VariantDef {
    pub fn field_index(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.as_ref() == name)
    }

    pub fn interned(&self) -> &'static VariantDef {
        let mut known = DEFINITIONS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(def) = known.get(self) {
            return def;
        }
        let def: &'static VariantDef = Box::leak(Box::new(self.clone()));
        known.insert(def);
        def
    }
}

#[repr(C, align(8))]
pub struct VariantData<T: ?Sized = [UnsafeCell<VmValue>]> {
    pub def: &'static VariantDef,
    pub class_id: u32,
    len: u32,
    slots: T,
}

type Head = VariantData<[UnsafeCell<VmValue>; 0]>;

pub const VARIANT_DEF_OFF: usize = std::mem::offset_of!(Head, def);
pub const VARIANT_CLASS_ID_OFF: usize = std::mem::offset_of!(Head, class_id);
pub const VARIANT_LEN_OFF: usize = std::mem::offset_of!(Head, len);
pub const VARIANT_SLOTS_OFF: usize = std::mem::offset_of!(Head, slots);

const _: () = assert!(std::mem::align_of::<VmValue>() <= 8);

pub const fn variant_slot_off(slot: usize) -> usize {
    crate::cell::HEADER_BYTES + VariantData::bytes_for(slot)
}

impl VariantData {
    pub const fn bytes_for(len: usize) -> usize {
        VARIANT_SLOTS_OFF + len * std::mem::size_of::<VmValue>()
    }

    #[inline(always)]
    pub fn tag(&self) -> i64 {
        self.def.tag
    }

    #[inline(always)]
    pub fn slots(&self) -> &[VmValue] {
        unsafe { &*(&raw const self.slots as *const [VmValue]) }
    }

    pub fn set_slot(&self, slot: usize, value: VmValue) -> bool {
        let Some(cell) = self.slots.get(slot) else {
            return false;
        };
        unsafe { *cell.get() = value };
        true
    }
}

#[derive(Clone, Copy)]
pub struct VariantRef(ptr::NonNull<VariantData>);

impl VariantRef {
    /// # Safety
    ///
    /// `at` must have room for `VariantData::bytes_for` the number of declared
    /// fields, and `slots` must yield at least that many values.
    #[inline]
    pub unsafe fn init_at(
        at: *mut u8,
        def: &'static VariantDef,
        class_id: u32,
        slots: impl Iterator<Item = VmValue>,
    ) -> Self {
        let len = def.fields.len();
        unsafe {
            let head = at as *mut Head;
            ptr::write(&raw mut (*head).def, def);
            ptr::write(&raw mut (*head).class_id, class_id);
            ptr::write(&raw mut (*head).len, len as u32);
            let first = at.add(VARIANT_SLOTS_OFF) as *mut VmValue;
            let mut written = 0;
            for value in slots.take(len) {
                ptr::write(first.add(written), value);
                written += 1;
            }
            assert_eq!(written, len, "a variant is born with every field");
            Self::from_data_ptr(at)
        }
    }

    /// # Safety
    ///
    /// `at` must point at a live, initialized `VariantData`.
    #[inline(always)]
    pub unsafe fn from_data_ptr(at: *mut u8) -> Self {
        unsafe {
            let len = ptr::read(&raw const (*(at as *const Head)).len) as usize;
            let data = ptr::slice_from_raw_parts_mut(at as *mut UnsafeCell<VmValue>, len)
                as *mut VariantData;
            Self(ptr::NonNull::new_unchecked(data))
        }
    }

    /// # Safety
    ///
    /// The cell must outlive `'a`.
    #[inline(always)]
    pub unsafe fn as_ref<'a>(self) -> &'a VariantData {
        unsafe { self.0.as_ref() }
    }
}

impl std::ops::Deref for VariantRef {
    type Target = VariantData;
    #[inline(always)]
    fn deref(&self) -> &VariantData {
        unsafe { self.0.as_ref() }
    }
}
