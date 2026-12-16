use super::ClassObj;
use crate::vm_value::{VmValue, KIND_ENUM};
use std::cell::{RefCell, UnsafeCell};
use std::ptr;
use std::rc::Rc;
use vn_core::layout::{
    ClassLayout, FieldLayout, ScalarRepr, TypeLayout, COMPACT_BOOL_NULL, COMPACT_CHAR_NULL,
    COMPACT_F32_NULL, COMPACT_NARROW_NULL, COMPACT_REF_NULL, COMPACT_VARIANT_NULL,
};

thread_local! {
    static LAYOUT_CACHE: RefCell<Option<(u32, Rc<ClassLayout>)>> = const { RefCell::new(None) };
}

pub(crate) fn invalidate_layout_cache() {
    LAYOUT_CACHE.with(|cache| *cache.borrow_mut() = None);
}

#[repr(C, align(8))]
pub struct InstanceData<T: ?Sized = [UnsafeCell<u8>]> {
    pub class_id: u32,
    pub payload_size: u32,
    payload: T,
}

pub const INST_CLASS_ID_OFF: usize =
    std::mem::offset_of!(InstanceData<[UnsafeCell<u8>; 0]>, class_id);
pub const INST_PAYLOAD_OFF: usize =
    std::mem::offset_of!(InstanceData<[UnsafeCell<u8>; 0]>, payload);

impl InstanceData {
    pub fn payload_size_of(class: &ClassObj) -> u32 {
        class.layout().payload_size
    }

    pub const fn bytes_for(payload_size: u32) -> usize {
        INST_PAYLOAD_OFF + (payload_size as usize).div_ceil(8) * 8
    }

    /// Writes a zeroed instance into `bytes_for(payload_size)` writable bytes at `at`.
    #[inline]
    pub unsafe fn init_at(at: *mut u8, class_id: u32, payload_size: u32) -> InstanceRef {
        unsafe {
            let payload_bytes = payload_size as usize;
            let data = ptr::slice_from_raw_parts_mut(at as *mut UnsafeCell<u8>, payload_bytes)
                as *mut InstanceData;
            ptr::write(ptr::addr_of_mut!((*data).class_id), class_id);
            ptr::write(ptr::addr_of_mut!((*data).payload_size), payload_size);
            let payload_ptr = ptr::addr_of_mut!((*data).payload) as *mut u8;
            ptr::write_bytes(payload_ptr, 0, payload_bytes);
            InstanceRef(ptr::NonNull::new_unchecked(data))
        }
    }

    #[inline(always)]
    pub fn raw_payload_ptr(&self) -> *mut u8 {
        self.payload.as_ptr() as *mut u8
    }

    #[inline(always)]
    unsafe fn read_i64(&self, offset: usize) -> i64 {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *const i64;
            ptr.read()
        }
    }

    #[inline(always)]
    unsafe fn read_f64(&self, offset: usize) -> f64 {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *const f64;
            ptr.read()
        }
    }

    #[inline(always)]
    unsafe fn read_narrow(&self, offset: usize, width: vn_core::IntKind) -> i64 {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset);
            match width {
                vn_core::IntKind::I8 => i64::from((ptr as *const i8).read()),
                vn_core::IntKind::I16 => i64::from((ptr as *const i16).read()),
                vn_core::IntKind::I32 => i64::from((ptr as *const i32).read()),
                vn_core::IntKind::U8 => i64::from((ptr as *const u8).read()),
                vn_core::IntKind::U16 => i64::from((ptr as *const u16).read()),
                vn_core::IntKind::U32 => i64::from((ptr as *const u32).read()),
                vn_core::IntKind::I64 | vn_core::IntKind::U64 => (ptr as *const i64).read(),
            }
        }
    }

    #[inline(always)]
    unsafe fn write_narrow(&self, offset: usize, width: vn_core::IntKind, val: i64) {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset);
            match width {
                vn_core::IntKind::I8 | vn_core::IntKind::U8 => ptr.write(val as u8),
                vn_core::IntKind::I16 | vn_core::IntKind::U16 => {
                    (ptr as *mut u16).write(val as u16)
                }
                vn_core::IntKind::I32 | vn_core::IntKind::U32 => {
                    (ptr as *mut u32).write(val as u32)
                }
                vn_core::IntKind::I64 | vn_core::IntKind::U64 => (ptr as *mut i64).write(val),
            }
        }
    }

    #[inline(always)]
    unsafe fn read_f32(&self, offset: usize) -> f32 {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *const f32;
            ptr.read()
        }
    }

    #[inline(always)]
    unsafe fn read_bool(&self, offset: usize) -> bool {
        unsafe { self.read_u8(offset) != 0 }
    }

    unsafe fn read_u8(&self, offset: usize) -> u8 {
        unsafe { *self.raw_payload_ptr().add(offset) }
    }

    #[inline(always)]
    unsafe fn read_u32(&self, offset: usize) -> u32 {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *const u32;
            ptr.read()
        }
    }

    unsafe fn read_u64(&self, offset: usize) -> u64 {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *const u64;
            ptr.read()
        }
    }

    #[inline(always)]
    unsafe fn read_vm_value(&self, offset: usize) -> VmValue {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *const VmValue;
            ptr.read()
        }
    }

    #[inline]
    fn layout(&self) -> Option<Rc<ClassLayout>> {
        let id = self.class_id;
        if let Some(cached) = LAYOUT_CACHE.with(|cache| {
            cache
                .borrow()
                .as_ref()
                .filter(|(cached_id, _)| *cached_id == id)
                .map(|(_, layout)| Rc::clone(layout))
        }) {
            return Some(cached);
        }
        let layout = ClassObj::find_by_id(id).map(|c| c.layout())?;
        LAYOUT_CACHE.with(|cache| *cache.borrow_mut() = Some((id, Rc::clone(&layout))));
        Some(layout)
    }

    #[inline]
    pub fn slot_count(&self) -> usize {
        self.layout().map(|l| l.field_count()).unwrap_or(0)
    }

    pub fn field_placement(&self, slot: usize) -> Option<(u32, u8)> {
        let layout = self.layout()?;
        let field = layout.get_field_by_index(slot)?;
        Some((
            field.offset,
            vn_core::layout::TypeLayout::of_field(field.kind)
                .repr
                .ic_code(),
        ))
    }

    #[inline]
    pub fn field_at(&self, slot: usize) -> Option<VmValue> {
        let layout = self.layout()?;
        let f = layout.get_field_by_index(slot)?;
        self.read_field(f)
    }

    #[inline]
    pub fn read_field_at(&self, offset: u32, tag: Option<vn_core::FieldKind>) -> Option<VmValue> {
        self.read_scalar(offset, &TypeLayout::of_field(tag))
    }

    #[inline]
    pub fn write_field_at(
        &self,
        offset: u32,
        tag: Option<vn_core::FieldKind>,
        val: VmValue,
    ) -> Result<(), &'static str> {
        self.write_scalar(offset, &TypeLayout::of_field(tag), val)
    }

    #[inline]
    pub fn set_field_at(&self, slot: usize, val: VmValue) -> bool {
        let Some(layout) = self.layout() else {
            return false;
        };
        let Some(f) = layout.get_field_by_index(slot) else {
            return false;
        };
        self.write_field(f, val).is_ok()
    }

    pub fn read_field(&self, f: &FieldLayout) -> Option<VmValue> {
        self.read_scalar(f.offset, &f.layout)
    }

    pub fn read_scalar(&self, offset: u32, layout: &TypeLayout) -> Option<VmValue> {
        let offset = offset as usize;
        if offset + layout.size as usize > self.payload_size as usize {
            return None;
        }
        unsafe {
            Some(match layout.repr {
                ScalarRepr::Bool => VmValue::from_bool(self.read_bool(offset)),
                ScalarRepr::NullableBool => match self.read_u8(offset) {
                    COMPACT_BOOL_NULL => VmValue::null(),
                    byte => VmValue::from_bool(byte != 0),
                },
                ScalarRepr::Char => VmValue::from_char(char::from_u32(self.read_u32(offset))?),
                ScalarRepr::NullableChar => match self.read_u32(offset) {
                    COMPACT_CHAR_NULL => VmValue::null(),
                    code => VmValue::from_char(char::from_u32(code)?),
                },
                ScalarRepr::I64 => VmValue::from_int(self.read_i64(offset)),
                ScalarRepr::U64 => VmValue::from_u64(self.read_u64(offset)),
                ScalarRepr::F64 => VmValue::from_f64(self.read_f64(offset)),
                ScalarRepr::F32 => VmValue::from_f32(self.read_f32(offset)),
                ScalarRepr::NullableF32 => match self.read_u64(offset) {
                    COMPACT_F32_NULL => VmValue::null(),
                    bits => VmValue::from_f32(f64::from_bits(bits) as f32),
                },
                ScalarRepr::Narrow(width) => VmValue::from_int(self.read_narrow(offset, width)),
                ScalarRepr::NullableNarrow(_) => match self.read_i64(offset) {
                    COMPACT_NARROW_NULL => VmValue::null(),
                    value => VmValue::from_int(value),
                },
                ScalarRepr::Variant => match self.read_u64(offset) {
                    COMPACT_VARIANT_NULL => VmValue::null(),
                    word => VmValue::from_raw_parts(KIND_ENUM, word),
                },
                ScalarRepr::Ref => {
                    let raw = self.read_u64(offset);
                    if raw == COMPACT_REF_NULL {
                        VmValue::null()
                    } else {
                        VmValue::from_heap(crate::HeapRef::from_addr_unchecked(raw))
                    }
                }
                ScalarRepr::Boxed => self.read_vm_value(offset),
            })
        }
    }

    pub fn write_field(&self, f: &FieldLayout, val: VmValue) -> Result<(), &'static str> {
        self.write_scalar(f.offset, &f.layout, val)
    }

    pub fn write_scalar(
        &self,
        offset: u32,
        layout: &TypeLayout,
        val: VmValue,
    ) -> Result<(), &'static str> {
        let offset = offset as usize;
        if offset + layout.size as usize > self.payload_size as usize {
            return Err("field offset exceeds instance payload");
        }
        unsafe {
            match layout.repr {
                ScalarRepr::Bool => {
                    if !val.is_bool() {
                        return Err("cannot store non-bool in a bool field");
                    }
                    self.write_bool(offset, val.as_bool());
                }
                ScalarRepr::Char => {
                    let Some(c) = val.as_char() else {
                        return Err("cannot store non-char in a char field");
                    };
                    self.write_u32(offset, u32::from(c));
                }
                ScalarRepr::NullableBool => {
                    if val.is_null() {
                        self.write_u8(offset, COMPACT_BOOL_NULL);
                    } else if val.is_bool() {
                        self.write_bool(offset, val.as_bool());
                    } else {
                        return Err("cannot store non-bool in a bool? field");
                    }
                }
                ScalarRepr::NullableChar => {
                    if val.is_null() {
                        self.write_u32(offset, COMPACT_CHAR_NULL);
                    } else if let Some(c) = val.as_char() {
                        self.write_u32(offset, u32::from(c));
                    } else {
                        return Err("cannot store non-char in a char? field");
                    }
                }
                ScalarRepr::Variant => {
                    if val.is_null() {
                        self.write_u64(offset, COMPACT_VARIANT_NULL);
                    } else if val.is_variant() {
                        self.write_u64(offset, val.raw_payload());
                    } else {
                        return Err("cannot store a non-enum value in an enum field");
                    }
                }
                ScalarRepr::I64 => {
                    if !val.is_int() {
                        return Err("cannot store non-int in an int field");
                    }
                    self.write_i64(offset, val.as_int());
                }
                ScalarRepr::U64 => {
                    if !val.is_u64() {
                        return Err("cannot store non-u64 in a u64 field");
                    }
                    self.write_u64(offset, val.as_u64());
                }
                ScalarRepr::F64 => {
                    if val.is_f64() {
                        self.write_f64(offset, val.as_f64());
                    } else if val.is_int() {
                        self.write_f64(offset, val.as_int() as f64);
                    } else if val.is_null() {
                        self.write_f64(offset, f64::NAN);
                    } else {
                        return Err("cannot store non-numeric in a float field");
                    }
                }
                ScalarRepr::Narrow(width) => {
                    if !val.is_int() {
                        return Err("cannot store non-int in an integer field");
                    }
                    if !width.contains(i128::from(val.as_int())) {
                        return Err("integer does not fit the field width");
                    }
                    self.write_narrow(offset, width, val.as_int());
                }
                ScalarRepr::NullableNarrow(width) => {
                    if val.is_null() {
                        self.write_i64(offset, COMPACT_NARROW_NULL);
                    } else if !val.is_int() {
                        return Err("cannot store non-int in an integer field");
                    } else if !width.contains(i128::from(val.as_int())) {
                        return Err("integer does not fit the field width");
                    } else {
                        self.write_i64(offset, val.as_int());
                    }
                }
                ScalarRepr::NullableF32 => {
                    if val.is_null() {
                        self.write_u64(offset, COMPACT_F32_NULL);
                    } else if val.is_f64() {
                        self.write_u64(offset, f64::from(val.as_f64() as f32).to_bits());
                    } else if val.is_int() {
                        self.write_u64(offset, f64::from(val.as_int() as f32).to_bits());
                    } else {
                        return Err("cannot store non-numeric in an f32 field");
                    }
                }
                ScalarRepr::F32 => {
                    if val.is_f64() {
                        self.write_f32(offset, val.as_f64() as f32);
                    } else if val.is_int() {
                        self.write_f32(offset, val.as_int() as f32);
                    } else {
                        return Err("cannot store non-numeric in an f32 field");
                    }
                }
                ScalarRepr::Ref => {
                    if val.is_null() {
                        self.write_u64(offset, COMPACT_REF_NULL);
                    } else if val.is_heap() {
                        self.write_u64(offset, val.as_heap().addr());
                    } else {
                        return Err("cannot store non-reference in a reference field");
                    }
                }
                ScalarRepr::Boxed => self.write_vm_value(offset, val),
            }
        }
        Ok(())
    }

    pub fn has_gc_references(&self) -> bool {
        self.layout()
            .is_some_and(|layout| !layout.gc.slots.is_empty())
    }

    pub fn for_each_reference(&self, mut f: impl FnMut(VmValue)) {
        let Some(layout) = self.layout() else {
            return;
        };
        for slot in &layout.gc.slots {
            if let Some(v) = self.read_gc_slot(slot.offset as usize, slot.repr) {
                f(v);
            }
        }
    }

    fn read_gc_slot(&self, offset: usize, repr: ScalarRepr) -> Option<VmValue> {
        unsafe {
            match repr {
                ScalarRepr::Ref => {
                    let raw = self.read_u64(offset);
                    crate::HeapRef::from_addr(raw).map(VmValue::from_heap)
                }
                ScalarRepr::Boxed => Some(self.read_vm_value(offset)),
                ScalarRepr::Bool
                | ScalarRepr::NullableBool
                | ScalarRepr::Char
                | ScalarRepr::NullableChar
                | ScalarRepr::I64
                | ScalarRepr::U64
                | ScalarRepr::F64
                | ScalarRepr::F32
                | ScalarRepr::NullableF32
                | ScalarRepr::Variant
                | ScalarRepr::Narrow(_)
                | ScalarRepr::NullableNarrow(_) => {
                    unreachable!("GcLayout lists only Ref and Boxed slots")
                }
            }
        }
    }

    #[inline(always)]
    unsafe fn write_i64(&self, offset: usize, val: i64) {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *mut i64;
            ptr.write(val);
        }
    }

    #[inline(always)]
    unsafe fn write_f64(&self, offset: usize, val: f64) {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *mut f64;
            ptr.write(val);
        }
    }

    #[inline(always)]
    unsafe fn write_f32(&self, offset: usize, val: f32) {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *mut f32;
            ptr.write(val);
        }
    }

    #[inline(always)]
    unsafe fn write_u32(&self, offset: usize, val: u32) {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *mut u32;
            ptr.write(val);
        }
    }

    unsafe fn write_bool(&self, offset: usize, val: bool) {
        unsafe { self.write_u8(offset, u8::from(val)) }
    }

    unsafe fn write_u8(&self, offset: usize, val: u8) {
        unsafe { *self.raw_payload_ptr().add(offset) = val }
    }

    #[inline(always)]
    unsafe fn write_u64(&self, offset: usize, val: u64) {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *mut u64;
            ptr.write(val);
        }
    }

    #[inline(always)]
    unsafe fn write_vm_value(&self, offset: usize, val: VmValue) {
        unsafe {
            let ptr = self.raw_payload_ptr().add(offset) as *mut VmValue;
            ptr.write(val);
        }
    }
}

#[derive(Clone, Copy)]
pub struct InstanceRef(ptr::NonNull<InstanceData>);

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

impl std::fmt::Debug for InstanceData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstanceData")
            .field("class_id", &self.class_id)
            .field("payload_size", &self.payload_size)
            .finish()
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

impl Eq for InstanceRef {}

impl std::hash::Hash for InstanceRef {
    #[inline(always)]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.0.as_ptr() as *const u8).hash(state);
    }
}
