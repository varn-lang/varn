use std::rc::Rc;
use std::sync::atomic::Ordering;

use super::mount::mount;
use super::pumps::{drain_hosts, has_pending_hosts, host_generation, host_wait, PumpGuard};
use super::queue::{Delivery, ReadyTask, Start, TaskQueue};
use super::suspend::{freeze, thaw};
use crate::exec::ctx::ExecCtx;
use crate::exec::VmSuspend;
use crate::generator::Entry;
use crate::task::{
    cancelled_error, interrupt, settle, stop_asked, Cancel, Outcome, Status, TaskCell,
};
use crate::value::VmValue;

const SPARE_VEC_CAPACITY: usize = 64;
const DEADLOCK: &str =
    "deadlock: this await can never complete, nothing left can finish the task it waits for";

fn recycle(ctx: &mut ExecCtx) {
    ctx.stack.gpr.clear();
    ctx.stack.fpr.clear();
    ctx.stack.refs.clear();
    ctx.stack.dyn_.clear();
    ctx.stack.allocs.clear();
    ctx.stack.gpr.shrink_to(SPARE_VEC_CAPACITY);
    ctx.stack.fpr.shrink_to(SPARE_VEC_CAPACITY);
    ctx.stack.refs.shrink_to(SPARE_VEC_CAPACITY);
    ctx.stack.dyn_.shrink_to(SPARE_VEC_CAPACITY);
    ctx.frames.clear();
    ctx.try_handlers.clear();
    ctx.open_upvalues.clear();
    ctx.running_generators.clear();
    ctx.pending_constructors.clear();
    ctx.pending_setters.clear();
    ctx.modules.exports.clear();
    ctx.stage.clear();
    ctx.vm_suspend = None;
    ctx.task_output = None;
    ctx.jit.suspend_buf = std::ptr::null_mut();
    ctx.jit.panic_error = None;
    ctx.jit.panic_obj = None;
    ctx.jit.suspend_resume_ip = None;
    ctx.jit.native_result = VmValue::null();
    ctx.jit.error_flag = 0;
    ctx.jit.osr_request = None;
}

fn finish(queue: &TaskQueue, mut ctx: Box<ExecCtx>, output: &Rc<TaskCell>, res: Outcome) {
    settle(&mut ctx, output, res);
    stop_asked(&mut ctx);
    recycle(&mut ctx);
    queue.give_spare(ctx);
}

fn failure_value(ctx: &mut ExecCtx, err: crate::error::RuntimeError) -> VmValue {
    crate::exec::exceptions::thrown_value_for(&err, ctx)
}

pub(crate) fn request_osr(ctx: &mut ExecCtx) {
    if let Some(frame) = ctx.frames.last()
        && frame.ip != 0
    {
        ctx.jit.osr_request = Some(vn_types::mir::OsrRequest { ip: frame.ip });
    }
}

pub(super) fn run_task(template: &mut ExecCtx, queue: &TaskQueue, ready: ReadyTask) {
    let ReadyTask {
        start,
        output,
        mut step,
    } = ready;
    if output.cancel() == Cancel::Asked && matches!(start, Start::Fresh(_)) {
        let reason = cancelled_error(template);
        settle(template, &output, Err(reason));
        stop_asked(template);
        return;
    }
    let mut ctx = queue
        .take_spare()
        .unwrap_or_else(|| Box::new(template.fork_for_task()));
    ctx.task_output = Some(Rc::clone(&output));
    let mut dest_reg = 0;
    let resumed = matches!(start, Start::Resume(_, _));
    let delivery = match start {
        Start::Fresh(lazy) => {
            mount(&mut ctx, &lazy, crate::frame::CallFrame::NO_RETURN_REG);
            Delivery::Nothing
        }
        Start::Resume(mut frozen, delivery) => {
            dest_reg = frozen.dest_reg;
            thaw(&mut ctx, &mut frozen);
            queue.give_shell(frozen);
            delivery
        }
        Start::Step(state) => match ctx.enter_generator(&state, state.resume_input()) {
            Ok(Entry::Done(_)) => {
                return match ctx.step_of(None) {
                    Ok(done) => finish(queue, ctx, &output, Ok(done)),
                    Err(err) => {
                        let thrown = failure_value(&mut ctx, err);
                        finish(queue, ctx, &output, Err(thrown))
                    }
                };
            }
            Ok(Entry::Mounted(_)) => {
                step = Some(state);
                Delivery::Nothing
            }
            Err(err) => {
                let thrown = failure_value(&mut ctx, err);
                return finish(queue, ctx, &output, Err(thrown));
            }
        },
    };
    match delivery {
        Delivery::Settled(cell) => {
            if matches!(cell.status(), Status::Resolved) {
                ctx.resolve_awaiter(dest_reg, cell.value());
            } else {
                ctx.reject_awaiter(cell.value());
            }
        }
        Delivery::Cancelled => deliver_cancel(&mut ctx, &output),
        Delivery::Nothing if resumed && output.cancel() == Cancel::Asked => {
            deliver_cancel(&mut ctx, &output);
        }
        Delivery::Nothing if resumed => request_osr(&mut ctx),
        Delivery::Nothing => {}
    }
    if let Some(state) = &step
        && ctx.running_generators.is_empty()
    {
        ctx.running_generators.push(Rc::clone(state));
    }
    let result = match ctx.run() {
        Ok(result) => result,
        Err(err) => {
            if let Some(state) = &step {
                state.close();
            }
            let thrown = failure_value(&mut ctx, err);
            return finish(queue, ctx, &output, Err(thrown));
        }
    };
    let (handle, dest_reg) = match ctx.vm_suspend.take() {
        Some(VmSuspend::Await { cell, dest_reg }) => (cell, dest_reg),
        None => {
            if let Some(state) = step {
                return match ctx.finish_step(&state, result) {
                    Ok(stepped) => finish(queue, ctx, &output, Ok(stepped)),
                    Err(err) => {
                        state.close();
                        let thrown = failure_value(&mut ctx, err);
                        finish(queue, ctx, &output, Err(thrown))
                    }
                };
            }
            return finish(queue, ctx, &output, Ok(result));
        }
    };
    let stats = &crate::profile::TASK_STATS;
    stats.parks.fetch_add(1, Ordering::Relaxed);
    let yielded = handle.is_yield();
    if yielded {
        stats.yields.fetch_add(1, Ordering::Relaxed);
    }
    let frozen = match freeze(&mut ctx, dest_reg, queue.take_shell()) {
        Ok(frozen) => frozen,
        Err(reason) => {
            let msg = format!("internal: task cannot be suspended: {reason}");
            let err = ctx.heap.alloc_str(&msg);
            return finish(queue, ctx, &output, Err(err));
        }
    };
    stats.released.fetch_add(1, Ordering::Relaxed);
    recycle(&mut ctx);
    queue.give_spare(ctx);
    if yielded {
        queue.push_ready(ReadyTask {
            start: Start::Resume(frozen, Delivery::Nothing),
            output,
            step,
        });
    } else {
        let asked = output.cancel() == Cancel::Asked;
        queue.park(Rc::clone(&output), handle, frozen, step);
        if asked {
            interrupt(template, &output);
            stop_asked(template);
        }
    }
}

fn deliver_cancel(ctx: &mut ExecCtx, output: &TaskCell) {
    output.set_cancel(Cancel::Delivered);
    let reason = cancelled_error(ctx);
    ctx.reject_awaiter(reason);
}

impl ExecCtx {
    pub(crate) fn queue(&self) -> &TaskQueue {
        &self.task_queue
    }

    pub fn pump_until(&mut self, target: &Rc<TaskCell>) {
        let detached = self.detach_upvalues();
        self.pump_detached(target);
        self.reattach_upvalues(detached);
        if target.is_pending() {
            let stuck = failure_value(self, crate::error::RuntimeError::new(DEADLOCK));
            settle(self, target, Err(stuck));
        }
    }

    pub(crate) fn drain_tasks(&mut self) {
        let detached = self.detach_upvalues();
        let idle = TaskCell::pending();
        let _guard = PumpGuard::enter(self, &idle);
        let queue = &*Rc::clone(&self.task_queue);
        loop {
            let entered = host_generation();
            if self.run_next_ready(queue) {
                continue;
            }
            if !(queue.has_live_parked() && has_pending_hosts()) {
                break;
            }
            host_wait(entered, || queue.has_inbox());
        }
        drop(_guard);
        self.reattach_upvalues(detached);
    }

    fn run_next_ready(&mut self, queue: &TaskQueue) -> bool {
        for cell in drain_hosts() {
            crate::exec::host_tasks::complete_host(self, &cell);
        }
        queue.collect_resumes();
        let Some(ready) = queue.pop_ready() else {
            return false;
        };
        run_task(self, queue, ready);
        true
    }

    fn pump_detached(&mut self, target: &Rc<TaskCell>) {
        let _guard = PumpGuard::enter(self, target);
        let queue = &*Rc::clone(&self.task_queue);
        loop {
            if !target.is_pending() {
                return;
            }
            let entered = host_generation();
            if !self.run_next_ready(queue) {
                if !(queue.has_inbox() || has_pending_hosts()) {
                    return;
                }
                host_wait(entered, || !target.is_pending() || queue.has_inbox());
            }
        }
    }
}
