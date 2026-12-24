use std::cell::Cell;
use std::rc::Rc;

use vn_types::ClassObj;

use crate::closure::VmClosure;
use crate::frame_store::FrameStore;
use crate::heap::HeapInner;
use crate::value::VmValue;

const INLINE_ARGS: usize = 3;

pub(crate) enum TaskArgs {
    Inline(u8, [Cell<VmValue>; INLINE_ARGS]),
    Heap(Vec<Cell<VmValue>>),
}

impl TaskArgs {
    pub(crate) fn collect(mut values: impl ExactSizeIterator<Item = VmValue>) -> Self {
        let len = values.len();
        if len > INLINE_ARGS {
            return TaskArgs::Heap(values.map(Cell::new).collect());
        }
        let inline = [
            Cell::new(VmValue::null()),
            Cell::new(VmValue::null()),
            Cell::new(VmValue::null()),
        ];
        for slot in inline.iter().take(len) {
            if let Some(v) = values.next() {
                slot.set(v);
            }
        }
        TaskArgs::Inline(len as u8, inline)
    }

    pub(crate) fn move_into(&self, stack: &mut FrameStore, frame: usize) {
        for (reg, cell) in self.cells().iter().enumerate() {
            stack.adopt_values(frame, reg, &[cell.get()], 1);
        }
    }

    pub(crate) fn cells(&self) -> &[Cell<VmValue>] {
        match self {
            TaskArgs::Inline(len, inline) => &inline[..*len as usize],
            TaskArgs::Heap(values) => values,
        }
    }
}

pub struct LazyTask {
    pub(crate) closure: Rc<VmClosure>,
    pub(crate) args: TaskArgs,
    pub(crate) current_class: Option<Rc<ClassObj>>,
    pub(crate) started: Cell<bool>,
}

impl std::fmt::Debug for LazyTask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "LazyTask({})",
            self.closure.proto.name.as_deref().unwrap_or("<anon>")
        )
    }
}

pub(crate) const STARTED_TWICE: &str =
    "a Task runs once: this one already started; `spawn` it and await the handle to share its result";

impl LazyTask {
    pub(crate) fn new(
        closure: Rc<VmClosure>,
        args: TaskArgs,
        current_class: Option<Rc<ClassObj>>,
    ) -> Self {
        Self {
            closure,
            args,
            current_class,
            started: Cell::new(false),
        }
    }

    pub(crate) fn start(&self) -> bool {
        !self.started.replace(true)
    }

    pub(crate) fn trace_values(&self, f: &mut dyn FnMut(VmValue)) {
        for cell in self.args.cells() {
            f(cell.get());
        }
        for uv in &self.closure.upvalues {
            f(uv.as_value());
        }
    }

    pub(super) fn holds_young_ref(&self, heap: &HeapInner) -> bool {
        let mut found = false;
        self.trace_values(&mut |v| found |= heap.is_young(v));
        found
    }
}
