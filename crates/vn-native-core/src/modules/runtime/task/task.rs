use vn_core::StdErrorClass;
use vn_macros::natives;
use vn_types::value::{endpoint_id, ChannelEndpoint, SendValue};
use vn_types::{GatherRule, HostOpen, NativeCtx, NativeError, VmValue};

fn reject_with_message(ctx: &mut dyn NativeCtx, message: &str) -> VmValue {
    let error = SendValue::error_value(ctx, StdErrorClass::Std.name(), message);
    ctx.task_rejected(error)
}

fn reject_closed(ctx: &mut dyn NativeCtx) -> VmValue {
    let error =
        SendValue::error_value(ctx, vn_types::value::CHANNEL_CLOSED_CLASS, "channel closed");
    ctx.task_rejected(error)
}

vn_macros::vn_record! {
    contract: "src/modules/runtime/task/task_runtime.vn",
    class: "Channel",
    struct ChannelRecord;
}

natives! {
    spawn(ctx, target, args) => (ctx.spawn_vm(target, args)).map_err(|e| NativeError::std(StdErrorClass::Std, e)),
    sleep(ctx, ms) => ctx.suspend_timer(ms.max(0) as u64),
    parallel(ctx, tasks) => (ctx.task_gather(tasks, GatherRule::All)).map_err(|e| NativeError::std(StdErrorClass::Std, e)),
    race(ctx, tasks) => {
        if ctx.array_len(tasks) == 0 {
            return Err(NativeError::range_error("Task.race requires at least one task".to_string()));
        }
        (ctx.task_gather(tasks, GatherRule::First)).map_err(|e| NativeError::std(StdErrorClass::Std, e))
    },
    cancelTask(ctx, handle_nv) => (ctx.task_cancel(handle_nv)).map_err(|e| NativeError::std(StdErrorClass::Std, e)),
    yieldTask(ctx) => ctx.task_yield(),
    channel(ctx, capacity) => {
        if capacity < 1 {
            return Err(NativeError::range_error("channel: capacity must be >= 1".to_string()));
        }
        let id = crate::runtime::channel::create(capacity as usize);
        let tx = ChannelEndpoint::Sender.alloc(ctx, id).map_err(|e| NativeError::std(StdErrorClass::Std, e))?;
        let rx = ChannelEndpoint::Receiver.alloc(ctx, id).map_err(|e| NativeError::std(StdErrorClass::Std, e))?;
        (ChannelRecord { tx, rx }.alloc(ctx)).map_err(|e| NativeError::std(StdErrorClass::Std, e))
    },
    class Sender {
        send(ctx, this, msg) => {
            let Some(id) = endpoint_id(ctx, this) else {
                return reject_closed(ctx);
            };
            let send_val = match ctx.to_sendable(msg) {
                Ok(v) => v,
                Err(e) => return reject_with_message(ctx, &format!("send: {e}")),
            };
            match crate::runtime::channel::send(id, send_val) {
                crate::runtime::channel::SendOutcome::Sent => {
                    let null = ctx.null_val();
                    ctx.task_resolved(null)
                }
                crate::runtime::channel::SendOutcome::Closed => reject_closed(ctx),
                crate::runtime::channel::SendOutcome::Parked(promise) => {
                    ctx.task_from_host(promise, HostOpen::SendAck)
                }
            }
        },
        close(ctx, this) => {
            if let Some(id) = endpoint_id(ctx, this) {
                crate::runtime::channel::close(id);
            }
        },
        dispose(ctx, this) => {
            if let Some(id) = endpoint_id(ctx, this) {
                crate::runtime::channel::close(id);
            }
        },
    }
    class Receiver {
        next(ctx, this) => {
            let finished = |ctx: &mut dyn NativeCtx| {
                let done = ctx.step_of(None)?;
                Ok::<_, NativeError>(ctx.task_resolved(done))
            };
            let Some(id) = endpoint_id(ctx, this) else {
                return finished(ctx);
            };
            match crate::runtime::channel::try_receive(id) {
                crate::runtime::channel::RecvOutcome::Item(item) => {
                    match item.to_value_ctx(ctx) {
                        Ok(value) => {
                            let step = ctx.step_of(Some(value))?;
                            Ok(ctx.task_resolved(step))
                        }
                        Err(message) => Ok(reject_with_message(ctx, &format!("receive: {message}"))),
                    }
                }
                crate::runtime::channel::RecvOutcome::Closed => finished(ctx),
                crate::runtime::channel::RecvOutcome::Parked(promise) => {
                    Ok(ctx.task_from_host(promise, HostOpen::ReceiveNext))
                }
            }
        },
        receive(ctx, this) => {
            let Some(id) = endpoint_id(ctx, this) else {
                return reject_closed(ctx);
            };
            match crate::runtime::channel::try_receive(id) {
                crate::runtime::channel::RecvOutcome::Item(item) => {
                    match item.to_value_ctx(ctx) {
                        Ok(value) => ctx.task_resolved(value),
                        Err(message) => reject_with_message(ctx, &format!("receive: {message}")),
                    }
                }
                crate::runtime::channel::RecvOutcome::Closed => reject_closed(ctx),
                crate::runtime::channel::RecvOutcome::Parked(promise) => {
                    ctx.task_from_host(promise, HostOpen::Receive)
                }
            }
        },
        dispose(ctx, this) => {
            if let Some(id) = endpoint_id(ctx, this) {
                crate::runtime::channel::close(id);
            }
        },
    }
    class Channel {
    }
    class ChannelClosed {
    }
}
