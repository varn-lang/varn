use crate::frame_store::{FrameStore, SlotAddr};
use crate::globals::ModuleGlobals;
use crate::heap::{upvalue_cell, Heap, HeapObj};
use crate::value::VmValue;
use std::cell::RefCell;
use std::rc::Rc;
use vn_types::chunk::{DirectCallSlot, PolyICSlot};
use vn_types::FunctionProto;
use vn_types::HeapRef;

#[derive(Debug, Clone, Copy)]
#[repr(transparent)]
pub struct VmUpvalue {
    cell: HeapRef,
}

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct UpvalueCell {
    pub value: VmValue,
    pub open: bool,
    slot: SlotAddr,
}

impl UpvalueCell {
    pub(crate) fn open(slot: SlotAddr) -> Self {
        Self {
            value: VmValue::null(),
            open: true,
            slot,
        }
    }

    fn home(&self) -> Option<SlotAddr> {
        self.open.then_some(self.slot)
    }
}

impl VmUpvalue {
    pub(crate) fn open(slot: SlotAddr, heap: &mut Heap) -> Self {
        let cell = heap.alloc(HeapObj::Upvalue(UpvalueCell::open(slot)));
        Self { cell }
    }

    pub(crate) fn as_value(&self) -> VmValue {
        VmValue::from_heap(self.cell)
    }

    pub fn read(&self, store: &FrameStore) -> VmValue {
        let cell = upvalue_cell(self.cell);
        match cell.home() {
            Some(slot) => store.get_addr(slot),
            None => cell.value,
        }
    }

    pub fn write(
        &self,
        val: VmValue,
        store: &mut FrameStore,
        heap: &mut Heap,
    ) -> crate::error::VmResult<()> {
        let cell = upvalue_cell(self.cell);
        match cell.home() {
            Some(slot) => store.set_addr(slot, val),
            None => {
                cell.value = val;
                heap.write_barrier(self.cell, val);
                Ok(())
            }
        }
    }

    pub(crate) fn close(&self, store: &FrameStore, heap: &mut Heap) {
        let cell = upvalue_cell(self.cell);
        if let Some(slot) = cell.home() {
            cell.value = store.get_addr(slot);
            cell.open = false;
        }
        heap.write_barrier(self.cell, cell.value);
    }

    pub(crate) fn reopen(&self, slot: SlotAddr, store: &mut FrameStore) {
        let cell = upvalue_cell(self.cell);
        let _ = store.set_addr(slot, cell.value);
        *cell = UpvalueCell::open(slot);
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

    pub globals: ModuleGlobals,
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
            globals: ModuleGlobals::NONE,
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
            globals: ModuleGlobals::NONE,
        };

        let _ = settings;
        closure
    }
    #[inline(always)]
    pub(crate) fn ic_cache_len(&self) -> usize {
        self.ic_cache.borrow().len()
    }
}
