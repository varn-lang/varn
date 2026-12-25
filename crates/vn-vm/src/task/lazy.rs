use std::rc::Rc;

use vn_types::ClassObj;

use crate::closure::VmClosure;
use crate::frame_store::FrameStore;
use crate::value::VmValue;

const INLINE_ARGS: usize = 3;

pub(crate) enum TaskArgs {
    Inline(u8, [VmValue; INLINE_ARGS]),
    Heap(Vec<VmValue>),
}

impl TaskArgs {
    pub(crate) fn collect(values: impl ExactSizeIterator<Item = VmValue>) -> Self {
        let len = values.len();
        if len > INLINE_ARGS {
            return TaskArgs::Heap(values.collect());
        }
        let mut inline = [VmValue::null(); INLINE_ARGS];
        for (slot, value) in inline.iter_mut().zip(values) {
            *slot = value;
        }
        TaskArgs::Inline(len as u8, inline)
    }

    pub(crate) fn move_into(&self, stack: &mut FrameStore, frame: usize) {
        let values = self.values();
        stack.adopt_values(frame, 0, values, values.len());
    }

    pub(crate) fn values(&self) -> &[VmValue] {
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
}

pub enum TaskStart {
    Waiting(Box<LazyTask>),
    Taken,
}

pub(crate) enum Claim {
    NotATask,
    Taken,
    Fresh(Box<LazyTask>),
}

impl TaskStart {
    pub(crate) fn claim(&mut self) -> Claim {
        match std::mem::replace(self, TaskStart::Taken) {
            TaskStart::Waiting(task) => Claim::Fresh(task),
            TaskStart::Taken => Claim::Taken,
        }
    }

    pub(crate) fn trace_values(&self, f: &mut dyn FnMut(VmValue)) {
        match self {
            TaskStart::Waiting(task) => task.trace_values(f),
            TaskStart::Taken => {}
        }
    }
}

impl std::fmt::Debug for TaskStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TaskStart::Waiting(task) => task.fmt(f),
            TaskStart::Taken => f.write_str("Task(started)"),
        }
    }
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
        }
    }

    pub(crate) fn trace_values(&self, f: &mut dyn FnMut(VmValue)) {
        self.args.values().iter().for_each(|&value| f(value));
        for uv in &self.closure.upvalues {
            f(uv.as_value());
        }
    }
}
