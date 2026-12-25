use std::rc::Rc;

use super::cell::{settle, Cancel, TaskCell};
use super::gather::abandon;
use crate::exec::ExecCtx;
use crate::value::VmValue;
use vn_types::value::SendValue;

const CANCELLED: &str = "Task cancelled";

pub(crate) fn cancel(ctx: &mut ExecCtx, cell: &Rc<TaskCell>) {
    ctx.queue().ask_to_stop(cell);
    stop_asked(ctx);
}

pub(crate) fn stop_asked(ctx: &mut ExecCtx) {
    while let Some(cell) = ctx.queue().next_to_stop() {
        stop(ctx, &cell);
    }
}

fn stop(ctx: &mut ExecCtx, cell: &Rc<TaskCell>) {
    if !cell.is_pending() || cell.is_yield() || cell.cancel() != Cancel::No {
        return;
    }
    if cell.is_host() {
        cell.acknowledge();
        stop_host(ctx, cell);
        return;
    }
    if cell.is_gather() {
        let reason = cancelled_error(ctx);
        abandon(ctx, cell, reason);
        return;
    }
    cell.set_cancel(Cancel::Asked);
    interrupt(ctx, cell);
}

pub(crate) fn interrupt(ctx: &mut ExecCtx, cell: &Rc<TaskCell>) {
    let Some((token, waiting_on)) = ctx.queue().wait_of(cell) else {
        return;
    };
    if !waiting_on.is_pending() {
        return;
    }
    if waiting_on.only_waited_by(token) {
        if waiting_on.is_host() {
            if stop_host(ctx, &waiting_on) {
                cell.set_cancel(Cancel::Delivered);
            }
            return;
        }
        if waiting_on.is_gather() {
            let reason = cancelled_error(ctx);
            if abandon(ctx, &waiting_on, reason) {
                cell.set_cancel(Cancel::Delivered);
            }
            return;
        }
    }
    waiting_on.forget_waiter(token);
    ctx.queue().wake(token);
}

fn stop_host(ctx: &mut ExecCtx, cell: &Rc<TaskCell>) -> bool {
    let Some(promise) = cell.host_promise() else {
        return false;
    };
    if promise.offer(Err(SendValue::Null)).is_err() {
        crate::exec::host_tasks::complete_host(ctx, cell);
        return false;
    }
    cell.take_host();
    let reason = cancelled_error(ctx);
    settle(ctx, cell, Err(reason));
    true
}

pub(crate) fn cancelled_error(ctx: &mut ExecCtx) -> VmValue {
    let mut error = crate::error::RuntimeError::new(CANCELLED);
    error.std = Some(Box::new(vn_types::StdErrorInfo {
        class: vn_core::StdErrorClass::Cancelled,
        fields: Vec::new(),
    }));
    crate::exec::exceptions::thrown_value_for(&error, ctx)
}

pub(super) fn is_cancellation(ctx: &mut ExecCtx, value: VmValue) -> bool {
    let Some(class) = ctx.std_error_class(vn_core::StdErrorClass::Cancelled) else {
        return false;
    };
    value.is_heap()
        && ctx
            .heap
            .instance(value.as_heap())
            .is_some_and(|error| error.class_id == class.id)
}
