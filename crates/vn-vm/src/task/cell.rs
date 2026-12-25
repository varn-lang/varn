use std::cell::{Cell, RefCell};
use std::rc::Rc;

use vn_types::{GatherRule, HostOpen, HostPromise};

use crate::exec::ExecCtx;
use crate::heap::{HeapInner, HeapObj, Owner};
use crate::value::VmValue;

use super::cancel::is_cancellation;
use super::errors::rejection_text;
use super::gather::{child_ended, Gather, Tie};
use super::*;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Status {
    Pending,
    Resolved,
    Rejected,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cancel {
    No,
    Asked,
    Delivered,
}

pub(crate) enum Waiter {
    Resume {
        inbox: Inbox,
        token: u64,
    },
    Gather {
        parent: Rc<TaskCell>,
        index: u32,
        tie: Tie,
    },
}

impl Waiter {
    fn resumes(&self, asked: u64) -> bool {
        match self {
            Waiter::Resume { token, .. } => *token == asked,
            Waiter::Gather { .. } => false,
        }
    }
}

#[derive(Default)]
struct Waiters {
    first: Option<Waiter>,
    more: Option<Box<Vec<Waiter>>>,
}

impl Waiters {
    fn push(&mut self, waiter: Waiter) {
        if self.first.is_none() {
            self.first = Some(waiter);
            return;
        }
        self.more.get_or_insert_with(Default::default).push(waiter);
    }

    fn iter(&self) -> impl Iterator<Item = &Waiter> {
        self.first
            .iter()
            .chain(self.more.iter().flat_map(|more| more.iter()))
    }

    fn forget(&mut self, token: u64) {
        if self.first.as_ref().is_some_and(|w| w.resumes(token)) {
            self.first = self.more.as_mut().and_then(|more| more.pop());
        } else if let Some(more) = &mut self.more
            && let Some(at) = more.iter().position(|w| w.resumes(token))
        {
            more.swap_remove(at);
        }
    }

    fn drain(self) -> impl Iterator<Item = Waiter> {
        self.first
            .into_iter()
            .chain(self.more.into_iter().flat_map(|more| *more))
    }
}

struct Extra {
    host: RefCell<Option<(HostPromise, HostOpen)>>,
    gather: Option<Gather>,
}

pub struct TaskCell {
    pub(crate) owner: Owner,
    status: Cell<Status>,
    yielded: bool,
    observed: Cell<bool>,
    cancel: Cell<Cancel>,
    parked: Cell<Option<u64>>,
    value: Cell<VmValue>,
    waiters: RefCell<Waiters>,
    extra: Option<Box<Extra>>,
}

impl std::fmt::Debug for TaskCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TaskCell({:?})", self.status.get())
    }
}

impl TaskCell {
    fn new(yielded: bool, extra: Option<Extra>, value: VmValue) -> Self {
        Self {
            owner: Owner::default(),
            status: Cell::new(Status::Pending),
            yielded,
            observed: Cell::new(false),
            cancel: Cell::new(Cancel::No),
            parked: Cell::new(None),
            value: Cell::new(value),
            waiters: RefCell::new(Waiters::default()),
            extra: extra.map(Box::new),
        }
    }

    pub(crate) fn pending() -> Rc<Self> {
        Rc::new(Self::new(false, None, VmValue::null()))
    }

    pub(crate) fn settled(outcome: Outcome) -> Rc<Self> {
        let (status, value) = match outcome {
            Ok(value) => (Status::Resolved, value),
            Err(error) => (Status::Rejected, error),
        };
        let cell = Self::new(false, None, value);
        cell.status.set(status);
        Rc::new(cell)
    }

    pub(crate) fn yielded() -> Rc<Self> {
        Rc::new(Self::new(true, None, VmValue::null()))
    }

    pub(crate) fn host(promise: HostPromise, open: HostOpen) -> Rc<Self> {
        Rc::new(Self::new(
            false,
            Some(Extra {
                host: RefCell::new(Some((promise, open))),
                gather: None,
            }),
            VmValue::null(),
        ))
    }

    pub(crate) fn gather_of(rule: GatherRule, results: VmValue, count: usize) -> Rc<Self> {
        Rc::new(Self::new(
            false,
            Some(Extra {
                host: RefCell::new(None),
                gather: Some(Gather::new(rule, count)),
            }),
            results,
        ))
    }

    pub(crate) fn own_child(self: &Rc<Self>, heap: &mut HeapInner, index: u32) -> Rc<TaskCell> {
        let child = Self::pending();
        if let Some(gather) = self.gather() {
            gather.adopt(&child);
        }
        child.gather_into(heap, self, index, Tie::Owned);
        child
    }

    pub(super) fn gather(&self) -> Option<&Gather> {
        self.extra.as_ref().and_then(|extra| extra.gather.as_ref())
    }

    #[inline]
    pub(crate) fn status(&self) -> Status {
        self.status.get()
    }

    #[inline]
    pub(crate) fn is_pending(&self) -> bool {
        self.status.get() == Status::Pending
    }

    pub(crate) fn is_gather(&self) -> bool {
        self.gather().is_some()
    }

    pub(crate) fn is_host(&self) -> bool {
        self.extra
            .as_ref()
            .is_some_and(|extra| extra.host.borrow().is_some())
    }

    #[inline]
    pub(crate) fn cancel(&self) -> Cancel {
        self.cancel.get()
    }

    pub(crate) fn set_cancel(&self, cancel: Cancel) {
        self.cancel.set(cancel);
    }

    pub(crate) fn parked(&self) -> Option<u64> {
        self.parked.get()
    }

    pub(crate) fn set_parked(&self, token: Option<u64>) {
        self.parked.set(token);
    }

    pub(super) fn held(&self) -> VmValue {
        self.value.get()
    }

    pub(super) fn hold(&self, heap: &mut HeapInner, value: VmValue) {
        self.value.set(value);
        heap.owner_barrier(&self.owner, value);
    }

    pub(crate) fn only_waited_by(&self, token: u64) -> bool {
        let waiters = self.waiters.borrow();
        let mut waiting = waiters.iter();
        waiting.next().is_some_and(|w| w.resumes(token)) && waiting.next().is_none()
    }

    pub(crate) fn forget_waiter(&self, token: u64) {
        self.waiters.borrow_mut().forget(token);
    }

    #[inline]
    pub(crate) fn is_yield(&self) -> bool {
        self.yielded
    }

    #[inline]
    pub(crate) fn value(&self) -> VmValue {
        self.observed.set(true);
        self.value.get()
    }

    pub(crate) fn acknowledge(&self) {
        self.observed.set(true);
    }

    pub(crate) fn rejection_unobserved(&self) -> bool {
        self.status.get() == Status::Rejected && !self.observed.get()
    }

    pub(crate) fn take_host(&self) -> Option<(HostPromise, HostOpen)> {
        self.extra.as_ref()?.host.borrow_mut().take()
    }

    pub(crate) fn host_promise(&self) -> Option<HostPromise> {
        let extra = self.extra.as_ref()?;
        let host = extra.host.borrow();
        host.as_ref().map(|(promise, _)| promise.clone())
    }

    pub(crate) fn watch(&self, inbox: &Inbox, token: u64) {
        if self.is_pending() {
            self.waiters.borrow_mut().push(Waiter::Resume {
                inbox: Rc::clone(inbox),
                token,
            });
        } else {
            inbox.borrow_mut().push_back(token);
        }
    }

    pub(crate) fn gather_into(
        &self,
        heap: &mut HeapInner,
        parent: &Rc<TaskCell>,
        index: u32,
        tie: Tie,
    ) -> bool {
        if !self.is_pending() {
            return false;
        }
        self.waiters.borrow_mut().push(Waiter::Gather {
            parent: Rc::clone(parent),
            index,
            tie,
        });
        if let Some(gathering) = parent.owner.get() {
            heap.owner_barrier(&self.owner, VmValue::from_heap(gathering));
        }
        true
    }

    pub(crate) fn trace(&self, value: &mut dyn FnMut(VmValue)) {
        value(self.value.get());
        if let Some(handle) = self.owner.get() {
            value(VmValue::from_heap(handle));
        }
        for waiter in self.waiters.borrow().iter() {
            match waiter {
                Waiter::Resume { .. } => {}
                Waiter::Gather { parent, .. } => {
                    if let Some(gathering) = parent.owner.get() {
                        value(VmValue::from_heap(gathering));
                    }
                }
            }
        }
    }
}

pub(crate) fn settle(ctx: &mut ExecCtx, cell: &Rc<TaskCell>, outcome: Outcome) {
    if !cell.is_pending() {
        return;
    }
    let (status, value) = match outcome {
        Ok(v) => (Status::Resolved, v),
        Err(e) => (Status::Rejected, e),
    };
    cell.status.set(status);
    cell.hold(&mut ctx.heap, value);
    let waited = cell.waiters.borrow().first.is_some();
    if !waited && status == Status::Resolved {
        return;
    }
    let waiters = std::mem::take(&mut *cell.waiters.borrow_mut());
    if status == Status::Rejected {
        if waited || stopped_as_asked(ctx, cell, value) {
            cell.observed.set(true);
        } else {
            let text = rejection_text(&ctx.heap, value);
            ctx.heap.unobserved_rejections.push((Rc::clone(cell), text));
        }
    }
    for waiter in waiters.drain() {
        match waiter {
            Waiter::Resume { inbox, token } => inbox.borrow_mut().push_back(token),
            Waiter::Gather { parent, index, tie } => {
                child_ended(ctx, &parent, index, tie, outcome_of(cell));
            }
        }
    }
}

fn stopped_as_asked(ctx: &mut ExecCtx, cell: &TaskCell, error: VmValue) -> bool {
    match cell.cancel() {
        Cancel::No => false,
        Cancel::Asked | Cancel::Delivered => is_cancellation(ctx, error),
    }
}

pub(super) fn outcome_of(cell: &TaskCell) -> Outcome {
    match cell.status.get() {
        Status::Resolved => Ok(cell.value()),
        Status::Rejected | Status::Pending => Err(cell.value()),
    }
}

#[inline]
pub(crate) fn alloc_lazy(heap: &mut HeapInner, task: LazyTask) -> VmValue {
    VmValue::from_heap(heap.alloc(HeapObj::Task(TaskStart::Waiting(Box::new(task)))))
}

pub(crate) fn alloc_handle(heap: &mut HeapInner, cell: Rc<TaskCell>) -> VmValue {
    let handle = heap.alloc(HeapObj::TaskHandle(Rc::clone(&cell)));
    cell.owner.set(handle);
    VmValue::from_heap(handle)
}

pub(crate) fn outcome_of_cell(cell: &TaskCell) -> Outcome {
    outcome_of(cell)
}
