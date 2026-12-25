use std::cell::{Cell, RefCell};
use std::rc::Rc;

use vn_types::GatherRule;

use super::cancel::stop_asked;
use super::cell::{outcome_of_cell, settle, Status, TaskCell};
use super::lazy::{Claim, LazyTask};
use super::{lazy_started_twice, Outcome};
use crate::exec::ExecCtx;
use crate::heap::{HeapInner, HeapObj};
use crate::value::VmValue;

pub(super) struct Gather {
    rule: GatherRule,
    next: Cell<u32>,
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
            next: Cell::new(0),
            owned: RefCell::new(Vec::new()),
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

fn results(heap: &HeapInner, parent: &TaskCell) -> Option<vn_types::VmArray> {
    match heap.get(parent.held().as_heap()) {
        Some(HeapObj::Array(array)) => Some(*array),
        Some(_) | None => None,
    }
}

fn store(heap: &mut HeapInner, parent: &TaskCell, index: u32, value: VmValue) {
    if let Some(array) = results(heap, parent) {
        array.set_vm(index as usize, value);
        heap.write_barrier(parent.held().as_heap(), value);
    }
}

pub(crate) fn next_child(ctx: &mut ExecCtx, parent: &Rc<TaskCell>) -> Option<(u32, Box<LazyTask>)> {
    let gather = parent.gather()?;
    while gather.verdict.get().is_none() {
        let given = results(&ctx.heap, parent)?;
        let index = gather.next.get();
        if index as usize >= given.len() {
            return None;
        }
        let given = given.get_vm(index as usize)?;
        gather.next.set(index + 1);
        match ctx.claim_task(given) {
            Claim::Fresh(task) => return Some((index, task)),
            Claim::Taken => {
                let reason = lazy_started_twice(ctx);
                child_ended(ctx, parent, index, Tie::Shared, Err(reason));
            }
            Claim::NotATask => match ctx.task_cell(given) {
                Some(child) => {
                    if !child.gather_into(&mut ctx.heap, parent, index, Tie::Shared) {
                        child_ended(ctx, parent, index, Tie::Shared, outcome_of_cell(&child));
                    }
                }
                None => child_ended(ctx, parent, index, Tie::Shared, Ok(given)),
            },
        }
        stop_asked(ctx);
    }
    None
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
                store(&mut ctx.heap, parent, index, value);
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
