use crate::exec::ctx::ExecCtx;
use crate::exec::ctx_tasks::AwaitStep;
use crate::value::VmValue;

pub(super) unsafe fn jit_suspend_at(ctx: &mut ExecCtx, frame_idx: usize, resume_ip: usize) -> ! {
    ctx.frames[frame_idx].ip = resume_ip;

    ctx.jit.suspend_resume_ip = None;

    let buf = ctx.jit.suspend_buf;
    if buf.is_null() {
        panic!("JIT suspend triggered but no jump buffer registered");
    }
    unsafe { crate::exec::ctx::my_longjmp(buf, 2) }
}

#[vn_macros::jit_slow(field = "spawn")]
pub(crate) extern "C" fn jit_spawn(ctx: *mut ExecCtx, task_tag: u64, task_payload: u64) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let task_val = VmValue::from_raw_parts(task_tag, task_payload);
        match ctx_ref.exec_spawn(task_val) {
            Ok(v) => ctx_ref.jit.native_result = v,
            Err(e) => super::construct::jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "await_helper")]
pub(crate) extern "C" fn jit_await(
    ctx: *mut ExecCtx,
    fut_tag: u64,
    fut_payload: u64,
    dest_reg: u32,
    resume_ip: usize,
) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let fut = VmValue::from_raw_parts(fut_tag, fut_payload);
        let caller_depth = ctx_ref.frames.len();
        ctx_ref.frames[caller_depth - 1].ip = resume_ip;
        let dest = dest_reg as u16;
        let step = ctx_ref.begin_await(fut, dest);
        settle_await(ctx_ref, step, caller_depth, dest, resume_ip);
    }
}

#[vn_macros::jit_slow(field = "await_call")]
pub(crate) extern "C" fn jit_await_call(
    ctx: *mut ExecCtx,
    window: *const VmValue,
    total: usize,
    dest_reg: u32,
    resume_ip: usize,
    out: *mut usize,
) -> usize {
    unsafe {
        let window = std::slice::from_raw_parts(window, total);
        enter_or_settle(&mut *ctx, dest_reg as u16, resume_ip, out, |ctx, dest| {
            ctx.await_call(window, dest)
        })
    }
}

#[vn_macros::jit_slow(field = "await_slot")]
pub(crate) extern "C" fn jit_await_slot(
    ctx: *mut ExecCtx,
    slot: usize,
    window: *const VmValue,
    total: usize,
    dest_reg: u32,
    resume_ip: usize,
    out: *mut usize,
) -> usize {
    unsafe {
        let window = std::slice::from_raw_parts(window, total);
        enter_or_settle(&mut *ctx, dest_reg as u16, resume_ip, out, |ctx, dest| {
            ctx.await_slot(slot, window, dest)
        })
    }
}

#[vn_macros::jit_slow(field = "await_interface")]
pub(crate) extern "C" fn jit_await_interface(
    ctx: *mut ExecCtx,
    selector: usize,
    window: *const VmValue,
    total: usize,
    dest_reg: u32,
    resume_ip: usize,
    out: *mut usize,
) -> usize {
    unsafe {
        let window = std::slice::from_raw_parts(window, total);
        enter_or_settle(&mut *ctx, dest_reg as u16, resume_ip, out, |ctx, dest| {
            ctx.await_interface(selector as u32, window, dest)
        })
    }
}

#[inline(always)]
unsafe fn enter_or_settle(
    ctx: &mut ExecCtx,
    dest: u16,
    resume_ip: usize,
    out: *mut usize,
    begin: impl FnOnce(&mut ExecCtx, u16) -> crate::error::VmResult<AwaitStep>,
) -> usize {
    let caller_depth = ctx.frames.len();
    ctx.frames[caller_depth - 1].ip = resume_ip;
    let step = begin(ctx, dest);
    if let Ok(AwaitStep::Entered) = step
        && let Some(entry) = mounted_entry(ctx, caller_depth)
    {
        let top = &ctx.frames[caller_depth];
        unsafe { out.write(std::rc::Rc::as_ptr(&top.closure) as usize) };
        unsafe { out.add(1).write(top.base) };
        return entry;
    }
    unsafe { settle_await(ctx, step, caller_depth, dest, resume_ip) };
    0
}

fn mounted_entry(ctx: &ExecCtx, caller_depth: usize) -> Option<usize> {
    if ctx.frames.len() != caller_depth + 1 {
        return None;
    }
    ctx.frames[caller_depth]
        .closure()
        .jit_fn()
        .map(|f| f as usize)
}

unsafe fn settle_await(
    ctx: &mut ExecCtx,
    step: crate::error::VmResult<AwaitStep>,
    caller_depth: usize,
    dest: u16,
    resume_ip: usize,
) {
    let resume_at = match step {
        Ok(AwaitStep::Ready(v)) => {
            ctx.resume_with_awaited(dest, v);
            return;
        }
        Ok(AwaitStep::Thrown(v)) => {
            ctx.jit.native_result = v;
            ctx.jit.error_flag = 1;
            return;
        }
        Ok(AwaitStep::Entered) => {
            if !unsafe { run_entered(ctx, caller_depth) } {
                return;
            }
            None
        }
        Ok(AwaitStep::Pending(cell)) => {
            ctx.vm_suspend = Some(crate::exec::VmSuspend::Await {
                cell,
                dest_reg: dest,
            });
            Some(resume_ip)
        }
        Err(e) => {
            unsafe { super::construct::jit_propagate_error(ctx, e) };
            return;
        }
    };
    ctx.jit.suspend_resume_ip = resume_at;
    let buf = ctx.jit.suspend_buf;
    if buf.is_null() {
        unsafe {
            super::construct::jit_propagate_error(
                ctx,
                crate::error::RuntimeError::new(
                    "JIT suspend triggered but no jump buffer registered",
                ),
            )
        };
        return;
    }
    unsafe { crate::exec::ctx::my_longjmp(buf, 2) }
}

unsafe fn run_entered(ctx: &mut ExecCtx, caller_depth: usize) -> bool {
    let outer = std::mem::replace(&mut ctx.jit.suspend_buf, std::ptr::null_mut());
    let ran = ctx.run_until(caller_depth);
    ctx.jit.suspend_buf = outer;
    match ran {
        Ok(_) => ctx.vm_suspend.is_some(),
        Err(e) => {
            unsafe { super::construct::jit_propagate_error(ctx, e) };
            false
        }
    }
}
