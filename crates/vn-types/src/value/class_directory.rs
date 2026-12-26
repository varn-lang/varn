use super::class::ClassObj;
use crate::vm_value::VmValue;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

#[repr(C, align(32))]
pub struct ClassEntry {
    methods: *const VmValue,
    method_count: usize,
    class: Weak<ClassObj>,
}

impl ClassEntry {
    pub const SIZE: usize = std::mem::size_of::<Self>();
    pub const METHODS_OFF: usize = std::mem::offset_of!(Self, methods);
    pub const METHOD_COUNT_OFF: usize = std::mem::offset_of!(Self, method_count);

    const fn vacant() -> Self {
        Self {
            methods: std::ptr::null(),
            method_count: 0,
            class: Weak::new(),
        }
    }
}

pub struct ClassDirectory {
    base: Cell<*const ClassEntry>,
    entries: RefCell<Vec<ClassEntry>>,
}

thread_local! {
    static CLASSES: ClassDirectory = const {
        ClassDirectory {
            base: Cell::new(std::ptr::null()),
            entries: RefCell::new(Vec::new()),
        }
    };
}

impl ClassDirectory {
    pub const BASE_OFF: usize = std::mem::offset_of!(Self, base);

    pub fn of_thread() -> *const Self {
        CLASSES.with(std::ptr::from_ref)
    }

    pub(super) fn register(class: &Rc<ClassObj>) {
        CLASSES.with(|directory| {
            let mut entries = directory.entries.borrow_mut();
            let at = class.id as usize;
            if entries.len() <= at {
                entries.resize_with(at + 1, ClassEntry::vacant);
                directory.base.set(entries.as_ptr());
            }
            entries[at].class = Rc::downgrade(class);
        });
        Self::publish_methods(class);
    }

    pub(super) fn publish_methods(class: &ClassObj) {
        CLASSES.with(|directory| {
            if let Some(entry) = directory.entries.borrow_mut().get_mut(class.id as usize)
                && std::ptr::eq(entry.class.as_ptr(), class)
            {
                let methods = class.vtable.borrow();
                entry.methods = methods.as_ptr();
                entry.method_count = methods.len();
            }
        });
    }

    pub(super) fn find(id: u32) -> Option<Rc<ClassObj>> {
        CLASSES.with(|directory| directory.entries.borrow().get(id as usize)?.class.upgrade())
    }

    pub(super) fn forget(class: &ClassObj) {
        let _ = CLASSES.try_with(|directory| {
            if let Some(entry) = directory.entries.borrow_mut().get_mut(class.id as usize)
                && std::ptr::eq(entry.class.as_ptr(), class)
            {
                entry.methods = std::ptr::null();
                entry.method_count = 0;
            }
        });
    }
}
