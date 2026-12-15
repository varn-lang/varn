use std::sync::atomic::Ordering;

use crate::closure::VmUpvalue;
use crate::exec::ctx::ExecCtx;
use crate::frame::{CallFrame, TryHandler};
use crate::frame_store::{FrameStore, SlotAddr};
use crate::value::VmValue;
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

fn release_dead_registers(ctx: &mut ExecCtx) {
    let Some(frame) = ctx.frames.last() else {
        return;
    };
    let table = &frame.closure().proto.suspend_live;
    let live = u32::try_from(frame.ip)
        .ok()
        .and_then(|ip| table.binary_search_by_key(&ip, |e| e.resume_ip).ok())
        .map(|at| &table[at].regs);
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

pub(crate) fn freeze(
    ctx: &mut ExecCtx,
    dest_reg: u16,
    mut into: Box<Frozen>,
) -> Result<Box<Frozen>, &'static str> {
    if !ctx.modules.exports.is_empty()
        || !ctx.pending_constructors.is_empty()
        || !ctx.pending_setters.is_empty()
    {
        return Err("module or constructor state is live");
    }
    ctx.frames.settle();
    for (_, uv) in &ctx.open_upvalues {
        uv.close(&ctx.stack, &mut ctx.heap);
    }
    release_dead_registers(ctx);
    into.exchange_stack(ctx);
    into.dest_reg = dest_reg;
    into.jit_error_flag = std::mem::replace(&mut ctx.jit.error_flag, 0);
    into.jit_native_result = std::mem::replace(&mut ctx.jit.native_result, VmValue::null());
    Ok(into)
}

pub(crate) fn thaw(ctx: &mut ExecCtx, frozen: &mut Frozen) {
    frozen.exchange_stack(ctx);
    for (slot, uv) in &ctx.open_upvalues {
        uv.reopen(*slot, &mut ctx.stack);
    }
    ctx.jit.error_flag = std::mem::replace(&mut frozen.jit_error_flag, 0);
    ctx.jit.native_result = std::mem::replace(&mut frozen.jit_native_result, VmValue::null());
}
