use std::cell::{Cell, RefCell};
use std::rc::Rc;

use vn_types::GatherRule;

use super::cell::{settle, Status, TaskCell};
use super::Outcome;
use crate::exec::ExecCtx;
use crate::heap::{HeapInner, HeapObj};
use crate::value::VmValue;

pub(super) struct Gather {
    rule: GatherRule,
    owned: RefCell<Vec<Rc<TaskCell>>>,
    running: Cell<usize>,
    remaining: Cell<usize>,
    verdict: Cell<Option<Status>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tie {
    Owned,
    Shared,
}

impl Gather {
    pub(super) fn new(rule: GatherRule, count: usize) -> Self {
        Self {
            rule,
            owned: RefCell::new(Vec::with_capacity(count)),
            running: Cell::new(0),
            remaining: Cell::new(count),
            verdict: Cell::new(None),
        }
    }

    pub(super) fn adopt(&self, child: &Rc<TaskCell>) {
        self.owned.borrow_mut().push(Rc::clone(child));
        self.running.set(self.running.get() + 1);
    }
}

fn store(heap: &mut HeapInner, results: VmValue, index: u32, value: VmValue) {
    let at = results.as_heap();
    let Some(HeapObj::Array(array)) = heap.get(at) else {
        return;
    };
    let array = *array;
    array.set_vm(index as usize, value);
    heap.write_barrier(at, value);
}

pub(crate) fn child_ended(
    ctx: &mut ExecCtx,
    parent: &Rc<TaskCell>,
    index: u32,
    tie: Tie,
    outcome: Outcome,
) {
    let Some(gather) = parent.gather() else {
        return;
    };
    if tie == Tie::Owned {
        gather.running.set(gather.running.get() - 1);
    }
    if gather.verdict.get().is_none() {
        match (gather.rule, outcome) {
            (GatherRule::All, Ok(value)) => {
                store(&mut ctx.heap, parent.held(), index, value);
                gather.remaining.set(gather.remaining.get() - 1);
                if gather.remaining.get() == 0 {
                    gather.verdict.set(Some(Status::Resolved));
                }
            }
            (GatherRule::First, Ok(value)) => decide(ctx, parent, gather, Ok(value)),
            (GatherRule::All | GatherRule::First, Err(error)) => {
                decide(ctx, parent, gather, Err(error));
            }
        }
    }
    close_if_ended(ctx, parent, gather);
}

pub(crate) fn abandon(ctx: &mut ExecCtx, parent: &Rc<TaskCell>, reason: VmValue) -> bool {
    let Some(gather) = parent.gather() else {
        return false;
    };
    if gather.verdict.get().is_some() {
        return false;
    }
    decide(ctx, parent, gather, Err(reason));
    close_if_ended(ctx, parent, gather);
    true
}

fn decide(ctx: &mut ExecCtx, parent: &Rc<TaskCell>, gather: &Gather, outcome: Outcome) {
    let (verdict, value) = match outcome {
        Ok(value) => (Status::Resolved, value),
        Err(error) => (Status::Rejected, error),
    };
    gather.verdict.set(Some(verdict));
    parent.hold(&mut ctx.heap, value);
    for child in gather.owned.borrow().iter() {
        ctx.queue().ask_to_stop(child);
    }
}

fn close_if_ended(ctx: &mut ExecCtx, parent: &Rc<TaskCell>, gather: &Gather) {
    let Some(verdict) = gather.verdict.get() else {
        return;
    };
    if gather.running.get() > 0 || !parent.is_pending() {
        return;
    }
    gather.owned.borrow_mut().clear();
    let value = parent.held();
    let outcome = match verdict {
        Status::Resolved => Ok(value),
        Status::Rejected | Status::Pending => Err(value),
    };
    settle(ctx, parent, outcome);
}
