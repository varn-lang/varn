use std::rc::Rc;
use std::sync::atomic::Ordering;

use super::mount::mount;
use super::pumps::{drain_hosts, has_pending_hosts, host_generation, host_wait, PumpGuard};
use super::queue::{Delivery, ReadyTask, Start, TaskQueue};
use super::suspend::{freeze, hold, reopen_upvalues, settle_wait, split, thaw, Suspended};
use crate::exec::ctx::ExecCtx;
use crate::exec::VmSuspend;
use crate::generator::{Entry, GenState};
use crate::task::{
    cancelled_error, child_ended, interrupt, next_child, settle, stop_asked, Cancel, LazyTask,
    Outcome, Status, TaskCell, Tie,
};
use crate::value::VmValue;

const STARTS_PER_TURN: usize = 64;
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
    ctx.jit.panic_error = None;
    ctx.jit.panic_obj = None;
    ctx.jit.suspended = 0;
    ctx.jit.native_result = VmValue::null();
    ctx.jit.error_flag = 0;
    ctx.jit.osr_request = None;
}

enum Ran {
    Ended(Outcome),
    Waits(Rc<TaskCell>, Suspended),
}

fn end(queue: &TaskQueue, mut ctx: Box<ExecCtx>, res: Outcome) -> Ran {
    recycle(&mut ctx);
    queue.give_spare(ctx);
    Ran::Ended(res)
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
    let ran = run_until_wait(template, queue, start, Some(&output), &mut step);
    conclude(template, queue, ran, output, step);
}

fn conclude(
    ctx: &mut ExecCtx,
    queue: &TaskQueue,
    ran: Ran,
    output: Rc<TaskCell>,
    step: Option<Rc<GenState>>,
) {
    match ran {
        Ran::Ended(outcome) => settle(ctx, &output, outcome),
        Ran::Waits(on, held) if on.is_yield() => queue.push_ready(ReadyTask {
            start: Start::Resume(held, Delivery::Nothing),
            output,
            step,
        }),
        Ran::Waits(on, held) => {
            queue.park(Rc::clone(&output), on, held, step);
            if output.cancel() == Cancel::Asked {
                interrupt(ctx, &output);
            }
        }
    }
    stop_asked(ctx);
}

fn run_until_wait(
    template: &mut ExecCtx,
    queue: &TaskQueue,
    start: Start,
    output: Option<&Rc<TaskCell>>,
    step: &mut Option<Rc<GenState>>,
) -> Ran {
    let ctx = match start {
        Start::Resume(Suspended::Held(mut ctx, dest_reg), delivery) => {
            queue.let_go();
            reopen_upvalues(&mut ctx);
            deliver(&mut ctx, delivery, dest_reg);
            ctx
        }
        Start::Resume(Suspended::Frozen(mut frozen), delivery) => {
            let mut ctx = spare_ctx(template, queue, output);
            let dest_reg = frozen.dest_reg;
            thaw(&mut ctx, &mut frozen);
            queue.give_shell(frozen);
            deliver(&mut ctx, delivery, dest_reg);
            ctx
        }
        Start::Fresh(lazy) => return run_here(template, queue, *lazy, output),
        Start::Step(state) => {
            let mut ctx = spare_ctx(template, queue, output);
            match ctx.enter_generator(&state, state.resume_input()) {
                Ok(Entry::Done(_)) => {
                    let done = ctx
                        .step_of(None)
                        .map_err(|err| failure_value(&mut ctx, err));
                    return end(queue, ctx, done);
                }
                Ok(Entry::Mounted(_)) => *step = Some(state),
                Err(err) => {
                    let thrown = failure_value(&mut ctx, err);
                    return end(queue, ctx, Err(thrown));
                }
            }
            ctx
        }
    };
    run_mounted(queue, ctx, step)
}

fn run_here(
    ctx: &mut ExecCtx,
    queue: &TaskQueue,
    task: LazyTask,
    output: Option<&Rc<TaskCell>>,
) -> Ran {
    let floor = ctx.frames.len();
    let outer_floor = ctx.frames.begin_task();
    let outer_output = std::mem::replace(&mut ctx.task_output, output.map(Rc::clone));
    let outer_result = std::mem::replace(&mut ctx.jit.native_result, VmValue::null());
    mount(ctx, task, crate::frame::CallFrame::NO_RETURN_REG);
    let ran = match ctx.run_mounted(floor) {
        Ok(value) => match ctx.vm_suspend.take() {
            None => Ran::Ended(Ok(value)),
            Some(VmSuspend::Await { cell, dest_reg }) => {
                leave_here(ctx, queue, floor, cell, dest_reg)
            }
        },
        Err(err) => Ran::Ended(Err(failure_value(ctx, err))),
    };
    ctx.jit.native_result = outer_result;
    ctx.task_output = outer_output;
    ctx.frames.end_task(outer_floor);
    ran
}

fn leave_here(
    ctx: &mut ExecCtx,
    queue: &TaskQueue,
    floor: usize,
    on: Rc<TaskCell>,
    dest_reg: u16,
) -> Ran {
    count_park(&on);
    match settle_wait(ctx, floor, dest_reg) {
        Ok(dest_reg) => {
            crate::profile::TASK_STATS
                .released
                .fetch_add(1, Ordering::Relaxed);
            Ran::Waits(on, split(ctx, floor, dest_reg, queue.take_shell()))
        }
        Err(reason) => {
            ctx.unwind_to(floor);
            ctx.try_handlers.retain(|h| h.frame_depth <= floor);
            Ran::Ended(Err(not_suspendable(ctx, reason)))
        }
    }
}

fn not_suspendable(ctx: &mut ExecCtx, reason: &str) -> VmValue {
    let msg = format!("internal: task cannot be suspended: {reason}");
    ctx.heap.alloc_str(&msg)
}

fn count_park(on: &TaskCell) {
    let stats = &crate::profile::TASK_STATS;
    stats.parks.fetch_add(1, Ordering::Relaxed);
    if on.is_yield() {
        stats.yields.fetch_add(1, Ordering::Relaxed);
    }
}

fn spare_ctx(
    template: &mut ExecCtx,
    queue: &TaskQueue,
    output: Option<&Rc<TaskCell>>,
) -> Box<ExecCtx> {
    let mut ctx = queue
        .take_spare()
        .unwrap_or_else(|| Box::new(template.fork_for_task()));
    ctx.task_output = output.map(Rc::clone);
    ctx
}

fn run_mounted(queue: &TaskQueue, mut ctx: Box<ExecCtx>, step: &mut Option<Rc<GenState>>) -> Ran {
    if let Some(state) = &*step
        && ctx.running_generators.is_empty()
    {
        ctx.running_generators.push(Rc::clone(state));
    }
    let ran = ctx.run();
    if let Ok(result) = ran {
        let Some(VmSuspend::Await { cell, dest_reg }) = ctx.vm_suspend.take() else {
            let outcome = match &*step {
                Some(state) => ctx.finish_step(state, result),
                None => Ok(result),
            };
            return ended(queue, ctx, outcome, step);
        };
        return suspend(queue, ctx, cell, dest_reg);
    }
    ended(queue, ctx, ran, step)
}

fn ended(
    queue: &TaskQueue,
    mut ctx: Box<ExecCtx>,
    ran: crate::error::VmResult<VmValue>,
    step: &Option<Rc<GenState>>,
) -> Ran {
    let outcome = ran.map_err(|err| {
        if let Some(state) = step {
            state.close();
        }
        failure_value(&mut ctx, err)
    });
    end(queue, ctx, outcome)
}

fn suspend(queue: &TaskQueue, mut ctx: Box<ExecCtx>, on: Rc<TaskCell>, dest_reg: u16) -> Ran {
    count_park(&on);
    match settle_wait(&mut ctx, 0, dest_reg) {
        Ok(dest_reg) if queue.may_hold() => Ran::Waits(on, hold(ctx, dest_reg)),
        Ok(dest_reg) => {
            let frozen = freeze(&mut ctx, dest_reg, queue.take_shell());
            crate::profile::TASK_STATS
                .released
                .fetch_add(1, Ordering::Relaxed);
            recycle(&mut ctx);
            queue.give_spare(ctx);
            Ran::Waits(on, frozen)
        }
        Err(reason) => {
            let err = not_suspendable(&mut ctx, reason);
            end(queue, ctx, Err(err))
        }
    }
}

fn deliver(ctx: &mut ExecCtx, delivery: Delivery, dest_reg: u16) {
    let asked = |output: &Rc<TaskCell>| output.cancel() == Cancel::Asked;
    match delivery {
        Delivery::Settled(cell) => {
            if matches!(cell.status(), Status::Resolved) {
                ctx.resolve_awaiter(dest_reg, cell.value());
            } else {
                ctx.reject_awaiter(cell.value());
            }
        }
        Delivery::Cancelled => deliver_cancel(ctx),
        Delivery::Nothing if ctx.task_output.as_ref().is_some_and(asked) => deliver_cancel(ctx),
        Delivery::Nothing => request_osr(ctx),
    }
}

fn deliver_cancel(ctx: &mut ExecCtx) {
    if let Some(output) = &ctx.task_output {
        output.set_cancel(Cancel::Delivered);
    }
    let reason = cancelled_error(ctx);
    ctx.reject_awaiter(reason);
}

impl ExecCtx {
    pub(crate) fn queue(&self) -> &TaskQueue {
        &self.task_queue
    }

    pub(crate) fn start_awaited(&mut self, awaited: &Rc<TaskCell>) {
        let queue = Rc::clone(&self.task_queue);
        if !queue.may_nest() || crate::frame::native_stack_low(self.jit.stack_floor) {
            if awaited.is_gather() {
                self.enqueue_gathered(awaited);
            }
            return;
        }
        if awaited.is_gather() {
            let detached = self.detach_upvalues();
            let guard = PumpGuard::enter(self, awaited);
            self.run_gathered(&queue, awaited);
            drop(guard);
            self.reattach_upvalues(detached);
        } else if let Some(ready) = queue.pop_ready_for(awaited) {
            let detached = self.detach_upvalues();
            let guard = PumpGuard::enter(self, awaited);
            run_task(self, &queue, ready);
            drop(guard);
            self.reattach_upvalues(detached);
        }
    }

    fn run_gathered(&mut self, queue: &TaskQueue, parent: &Rc<TaskCell>) {
        let mut waiting = 0;
        while let Some((index, child)) = next_child(self, parent) {
            let ran = run_until_wait(self, queue, Start::Fresh(child), None, &mut None);
            match ran {
                Ran::Ended(outcome) => {
                    child_ended(self, parent, index, Tie::Shared, outcome);
                    stop_asked(self);
                }
                Ran::Waits(on, mut held) => {
                    let output = parent.own_child(&mut self.heap, index);
                    held.belongs_to(&output);
                    let ran = Ran::Waits(on, held);
                    conclude(self, queue, ran, output, None);
                    waiting += 1;
                    if waiting % STARTS_PER_TURN == 0 {
                        self.take_turns(queue);
                    }
                }
            }
        }
    }

    fn take_turns(&mut self, queue: &TaskQueue) {
        for _ in 0..STARTS_PER_TURN {
            if !self.run_next_ready(queue) {
                return;
            }
        }
    }

    fn enqueue_gathered(&mut self, parent: &Rc<TaskCell>) {
        while let Some((index, child)) = next_child(self, parent) {
            let output = parent.own_child(&mut self.heap, index);
            super::enqueue_detached(self, child, output);
        }
        stop_asked(self);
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

    pub(crate) fn give_turn(&mut self, turn: &Rc<TaskCell>) {
        let detached = self.detach_upvalues();
        let guard = PumpGuard::enter(self, turn);
        let queue = &*Rc::clone(&self.task_queue);
        self.gather_ready(queue);
        for _ in 0..queue.ready_count() {
            self.run_next_ready(queue);
        }
        drop(guard);
        self.reattach_upvalues(detached);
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

    fn gather_ready(&mut self, queue: &TaskQueue) {
        for cell in drain_hosts() {
            crate::exec::host_tasks::complete_host(self, &cell);
        }
        queue.collect_resumes();
    }

    fn run_next_ready(&mut self, queue: &TaskQueue) -> bool {
        self.gather_ready(queue);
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
