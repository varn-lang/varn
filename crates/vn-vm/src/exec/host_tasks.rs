use std::rc::Rc;

use vn_types::value::SendValue;
use vn_types::{Completion, HostOpen};

use super::ctx::ExecCtx;
use crate::task::{settle, Outcome, TaskCell};
use crate::value::VmValue;

pub(crate) fn complete_host(ctx: &mut ExecCtx, cell: &Rc<TaskCell>) {
    let Some((promise, open)) = cell.take_host() else {
        return;
    };
    let Some(done) = promise.peek() else {
        return;
    };
    let outcome = materialize(ctx, done, open);
    settle(&mut ctx.heap, cell, outcome);
}

fn open_value(ctx: &mut ExecCtx, sv: &SendValue) -> Outcome {
    sv.to_value_ctx(ctx).map_err(|message| {
        SendValue::error_value(ctx, vn_core::StdErrorClass::Std.name(), &message)
    })
}

fn step(ctx: &mut ExecCtx, item: Option<VmValue>) -> Outcome {
    ctx.step_of(item).map_err(|failure| {
        SendValue::error_value(
            ctx,
            vn_core::StdErrorClass::Std.name(),
            &failure.to_string(),
        )
    })
}

fn closed_error(ctx: &mut ExecCtx) -> VmValue {
    SendValue::error_value(ctx, vn_types::value::CHANNEL_CLOSED_CLASS, "channel closed")
}

fn materialize(ctx: &mut ExecCtx, done: Completion, open: HostOpen) -> Outcome {
    match (open, done) {
        (HostOpen::Plain, Ok(sv)) => open_value(ctx, &sv),
        (HostOpen::Plain, Err(sv)) => Err(open_value(ctx, &sv).unwrap_or_else(|failure| failure)),
        (HostOpen::ReceiveNext, Ok(sv)) => {
            let item = open_value(ctx, &sv)?;
            step(ctx, Some(item))
        }
        (HostOpen::ReceiveNext, Err(_)) => step(ctx, None),
        (HostOpen::Receive, Ok(sv)) => open_value(ctx, &sv),
        (HostOpen::Receive, Err(_)) => Err(closed_error(ctx)),
        (HostOpen::SendAck, Ok(SendValue::Bool(true))) => Ok(VmValue::null()),
        (HostOpen::SendAck, _) => Err(closed_error(ctx)),
    }
}
