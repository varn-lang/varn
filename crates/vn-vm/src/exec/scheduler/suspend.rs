use std::rc::Rc;
use std::sync::atomic::Ordering;

use crate::closure::VmUpvalue;
use crate::exec::ctx::ExecCtx;
use crate::frame::{CallFrame, TryHandler};
use crate::frame_store::{FrameStore, SlotAddr};
use crate::task::TaskCell;
use crate::value::VmValue;
use vn_types::chunk::SuspendLive;
use vn_types::register_meta::SlotClass;

pub(crate) struct Frozen {
    stack: FrameStore,
    frames: Vec<CallFrame>,
    try_handlers: Vec<TryHandler>,
    open_upvalues: Vec<(SlotAddr, VmUpvalue)>,
    pub(crate) dest_reg: u16,
    jit_error_flag: u64,
    jit_native_result: VmValue,
}

pub(crate) enum Suspended {
    Held(Box<ExecCtx>, u16),
    Frozen(Box<Frozen>),
}

impl Default for Frozen {
    fn default() -> Self {
        Self {
            stack: FrameStore::new_for_task(),
            frames: Vec::new(),
            try_handlers: Vec::new(),
            open_upvalues: Vec::new(),
            dest_reg: 0,
            jit_error_flag: 0,
            jit_native_result: VmValue::null(),
        }
    }
}

impl Frozen {
    pub(crate) fn trace(&self, value: &mut dyn FnMut(VmValue)) {
        value(self.jit_native_result);
        crate::exec::ctx_gc::trace_stack(&self.stack, &self.frames, value);
        for (_, uv) in &self.open_upvalues {
            value(uv.as_value());
        }
    }

    fn exchange_stack(&mut self, ctx: &mut ExecCtx) {
        std::mem::swap(&mut self.stack, &mut ctx.stack);
        ctx.frames.exchange(&mut self.frames);
        std::mem::swap(&mut self.try_handlers, &mut ctx.try_handlers);
        std::mem::swap(&mut self.open_upvalues, &mut ctx.open_upvalues);
    }
}

fn resume_point(frame: &CallFrame) -> Option<&SuspendLive> {
    let table = &frame.closure().proto.suspend_live;
    let ip = u32::try_from(frame.ip).ok()?;
    let at = table.binary_search_by_key(&ip, |e| e.resume_ip).ok()?;
    Some(&table[at])
}

fn leave_returning_frames(ctx: &mut ExecCtx, floor: usize, dest_reg: u16) -> u16 {
    let mut dest_reg = dest_reg;
    while ctx.frames.len() > floor + 1 {
        let depth = ctx.frames.len();
        let returns = ctx.frames.last().is_some_and(|frame| {
            frame.awaited && resume_point(frame).is_some_and(|at| at.returns_awaited)
        });
        if !returns
            || ctx
                .try_handlers
                .last()
                .is_some_and(|h| h.frame_depth >= depth)
        {
            break;
        }
        if let Some(frame) = ctx.frames.pop() {
            dest_reg = frame.return_reg;
            ctx.drop_frame_storage(frame.base);
        }
    }
    dest_reg
}

fn release_dead_registers(ctx: &mut ExecCtx) {
    let Some(frame) = ctx.frames.last() else {
        return;
    };
    let live = resume_point(frame).map(|at| &at.regs);
    let stats = &crate::profile::TASK_STATS;
    let Some(live) = live else {
        stats.prune_miss.fetch_add(1, Ordering::Relaxed);
        return;
    };
    stats.prune_hit.fetch_add(1, Ordering::Relaxed);
    let alloc = &ctx.stack.allocs[frame.base];
    for (reg, &(class, idx)) in alloc.layout.slots.iter().enumerate() {
        if live.binary_search(&(reg as u16)).is_ok() {
            continue;
        }
        let at = (alloc.bases[class.index()] + idx) as usize;
        match class {
            SlotClass::Gpr | SlotClass::Uns | SlotClass::Fpr | SlotClass::Fpr32 => {}
            SlotClass::Ref => ctx.stack.refs[at] = None,
            SlotClass::Dyn => ctx.stack.dyn_[at] = VmValue::null(),
        }
    }
}

impl Suspended {
    pub(crate) fn belongs_to(&mut self, output: &Rc<TaskCell>) {
        match self {
            Suspended::Held(ctx, _) => ctx.task_output = Some(Rc::clone(output)),
            Suspended::Frozen(_) => {}
        }
    }
}

pub(crate) fn settle_wait(
    ctx: &mut ExecCtx,
    floor: usize,
    dest_reg: u16,
) -> Result<u16, &'static str> {
    let in_task = |depth: &usize| *depth >= floor;
    if ctx.modules.exports.keys().any(in_task)
        || ctx.pending_constructors.iter().any(|(at, _)| in_task(at))
        || ctx.pending_setters.iter().any(|(at, _)| in_task(at))
    {
        return Err("module or constructor state is live");
    }
    ctx.frames.settle();
    let dest_reg = leave_returning_frames(ctx, floor, dest_reg);
    for (_, uv) in &ctx.open_upvalues {
        uv.close(&ctx.stack, &mut ctx.heap);
    }
    release_dead_registers(ctx);
    Ok(dest_reg)
}

pub(crate) fn hold(mut ctx: Box<ExecCtx>, dest_reg: u16) -> Suspended {
    ctx.stage.clear();
    Suspended::Held(ctx, dest_reg)
}

pub(crate) fn reopen_upvalues(ctx: &mut ExecCtx) {
    for (slot, uv) in &ctx.open_upvalues {
        uv.reopen(*slot, &mut ctx.stack);
    }
}

pub(crate) fn freeze(ctx: &mut ExecCtx, dest_reg: u16, mut into: Box<Frozen>) -> Suspended {
    into.exchange_stack(ctx);
    into.dest_reg = dest_reg;
    into.jit_error_flag = std::mem::replace(&mut ctx.jit.error_flag, 0);
    into.jit_native_result = std::mem::replace(&mut ctx.jit.native_result, VmValue::null());
    Suspended::Frozen(into)
}

pub(crate) fn split(
    ctx: &mut ExecCtx,
    floor: usize,
    dest_reg: u16,
    mut into: Box<Frozen>,
) -> Suspended {
    let first = ctx.stack.allocs.len() - allocs_from(&ctx.frames, floor);
    let bases = ctx.stack.bases_from(first);
    ctx.stack.split_into(first, &mut into.stack);
    ctx.frames.split_into(floor, &mut into.frames);
    for frame in &mut into.frames {
        if frame.base != CallFrame::NO_ACTIVATION {
            frame.base -= first;
        }
    }
    let handlers = ctx
        .try_handlers
        .partition_point(|handler| handler.frame_depth <= floor);
    into.try_handlers
        .extend(ctx.try_handlers.drain(handlers..).map(|mut handler| {
            handler.frame_depth -= floor;
            handler
        }));
    into.open_upvalues
        .extend(ctx.open_upvalues.drain(..).map(|(mut slot, upvalue)| {
            slot.idx -= bases[slot.class.index()];
            (slot, upvalue)
        }));
    into.dest_reg = dest_reg;
    Suspended::Frozen(into)
}

fn allocs_from(frames: &[CallFrame], floor: usize) -> usize {
    frames[floor..]
        .iter()
        .filter(|frame| frame.base != CallFrame::NO_ACTIVATION)
        .count()
}

pub(crate) fn thaw(ctx: &mut ExecCtx, frozen: &mut Frozen) {
    frozen.exchange_stack(ctx);
    reopen_upvalues(ctx);
    ctx.jit.error_flag = std::mem::replace(&mut frozen.jit_error_flag, 0);
    ctx.jit.native_result = std::mem::replace(&mut frozen.jit_native_result, VmValue::null());
}
