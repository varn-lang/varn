use crate::frame_store::{FrameStore, SlotAddr};
use crate::value::VmValue;
use std::cell::RefCell;
use std::rc::Rc;
use vn_types::chunk::{DirectCallSlot, PolyICSlot};
use vn_types::FunctionProto;

#[derive(Debug, Clone)]
pub struct VmUpvalue {
    pub inner: Rc<RefCell<VmUpvalueInner>>,
}

#[derive(Debug, Clone)]
pub struct VmUpvalueInner {
    pub value: VmValue,
    pub stack_slot: Option<SlotAddr>,
    pub owner: std::cell::Cell<u64>,
}

impl VmUpvalue {
    pub(crate) fn open(stack_slot: SlotAddr) -> Self {
        Self {
            inner: Rc::new(RefCell::new(VmUpvalueInner {
                value: VmValue::null(),
                stack_slot: Some(stack_slot),
                owner: std::cell::Cell::new(0),
            })),
        }
    }

    pub(crate) fn set_owner(&self, owner: vn_types::HeapRef) {
        self.inner.borrow().owner.set(owner.addr());
    }

    /// The owning closure address, or 0 when none. Non-zero values always come
    /// from `set_owner` with a live `HeapRef`, so they stay valid heap addresses.
    pub fn owner(&self) -> u64 {
        self.inner.borrow().owner.get()
    }

    pub(crate) fn traced_value(&self) -> VmValue {
        self.inner
            .try_borrow()
            .expect("an upvalue is never borrowed across a collection safepoint")
            .value
    }

    pub fn read(&self, store: &FrameStore) -> VmValue {
        let g = self.inner.borrow_mut();
        match g.stack_slot {
            Some(slot) => store.get_addr(slot),
            None => g.value,
        }
    }

    pub fn write(&self, val: VmValue, store: &mut FrameStore) -> crate::error::VmResult<()> {
        let mut g = self.inner.borrow_mut();
        match g.stack_slot {
            Some(slot) => store.set_addr(slot, val),
            None => {
                g.value = val;
                Ok(())
            }
        }
    }

    pub(crate) fn close(&self, store: &FrameStore) {
        let mut g = self.inner.borrow_mut();
        if let Some(slot) = g.stack_slot.take() {
            g.value = store.get_addr(slot);
        }
    }

    pub(crate) fn reopen(&self, slot: SlotAddr, store: &mut FrameStore) {
        let mut g = self.inner.borrow_mut();
        let _ = store.set_addr(slot, g.value);
        g.stack_slot = Some(slot);
    }
}

#[derive(Debug, Clone)]
#[repr(C)]
pub struct VmClosure {
    pub proto: Rc<FunctionProto>,
    pub upvalues: Vec<VmUpvalue>,
    pub constants: Rc<Vec<VmValue>>,
    pub ic_cache: Rc<RefCell<Vec<PolyICSlot>>>,
    pub feedback: Rc<RefCell<vn_types::chunk::FeedbackVector>>,

    pub ic_entries: *const PolyICSlot,

    pub direct_entries: *const DirectCallSlot,

    pub module_base: u32,
}

impl VmClosure {
    pub(crate) fn new(
        proto: Rc<FunctionProto>,
        constants: Vec<VmValue>,
        settings: crate::settings::ExecSettings,
    ) -> Self {
        proto.ensure_ic();
        proto.ensure_direct();
        let ic_cache = Rc::clone(&proto.ic_cache);
        let feedback = Rc::clone(&proto.feedback);
        let ic_entries = unsafe { (*ic_cache.as_ptr()).as_ptr() };
        let direct_cache = Rc::clone(&proto.direct_cache);
        let direct_entries = unsafe { (*direct_cache.as_ptr()).as_ptr() };
        let closure = Self {
            proto,
            upvalues: Vec::new(),
            constants: Rc::new(constants),
            ic_cache,
            feedback,
            ic_entries,
            direct_entries,
            module_base: 0,
        };

        let _ = settings;
        closure
    }

    pub(crate) fn with_upvalues(
        proto: Rc<FunctionProto>,
        upvalues: Vec<VmUpvalue>,
        constants: Rc<Vec<VmValue>>,
        settings: crate::settings::ExecSettings,
    ) -> Self {
        proto.ensure_ic();
        proto.ensure_direct();
        let ic_cache = Rc::clone(&proto.ic_cache);
        let feedback = Rc::clone(&proto.feedback);
        let ic_entries = unsafe { (*ic_cache.as_ptr()).as_ptr() };
        let direct_cache = Rc::clone(&proto.direct_cache);
        let direct_entries = unsafe { (*direct_cache.as_ptr()).as_ptr() };
        let closure = Self {
            proto,
            upvalues,
            constants,
            ic_cache,
            feedback,
            ic_entries,
            direct_entries,
            module_base: 0,
        };

        let _ = settings;
        closure
    }
    #[inline(always)]
    pub(crate) fn ic_cache_len(&self) -> usize {
        self.ic_cache.borrow().len()
    }
}
