use crate::closure::VmClosure;
use crate::error::VmOutcome;
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

#[inline(always)]
unsafe fn execute_jit_frame(
    ctx: *mut ExecCtx,
    jit_fn: vn_jit_image::JitFn,
    closure_ptr: *const VmClosure,
    base: usize,
) -> VmValue {
    let exits_len = unsafe { (*ctx).jit.exits_saved.len() };
    let frameless_depth = unsafe { (*ctx).jit.frameless_depth };
    unsafe { (*ctx).jit.exits_saved.push((*ctx).jit.exit) };
    unsafe { (*ctx).jit.exit = vn_jit_image::stack_roots::JitExit::default() };
    let val = unsafe {
        (jit_fn)(
            std::ptr::null_mut(),
            closure_ptr as *const std::ffi::c_void,
            base,
            ctx as *mut std::ffi::c_void,
        )
    };
    unsafe { restore_exit(ctx, exits_len) };
    unsafe { (*ctx).jit.frameless_depth = frameless_depth };
    val
}

unsafe fn restore_exit(ctx: *mut ExecCtx, exits_len: usize) {
    let ctx = unsafe { &mut *ctx };
    ctx.jit.exit = ctx.jit.exits_saved[exits_len];
    ctx.jit.exits_saved.truncate(exits_len);
}
#[allow(dangerous_implicit_autorefs)]
pub(crate) unsafe fn run_compiled_frame(
    ctx: *mut ExecCtx,
    jit_fn: vn_jit_image::JitFn,
    closure_ptr: *const VmClosure,
    closure: &VmClosure,
    frame_idx: usize,
    depth: usize,
    is_first_entry: bool,
    is_osr: bool,
) -> VmOutcome {
    if is_first_entry {
        vn_jit_image::JitStats::bump(&vn_jit_image::JIT_STATS.jit_runs);
    }
    if is_osr {
        vn_jit_image::JitStats::bump(&vn_jit_image::JIT_STATS.osr_entries);
        let owner = frame_idx + 1;
        unsafe { (*ctx).try_handlers.retain(|h| h.frame_depth != owner) };
    }
    if unsafe { (*ctx).settings.trace } {
        let what = if is_osr { "JIT OSR" } else { "JIT ENTRY" };
        let at = unsafe { (*ctx).frames[frame_idx].ip };
        unsafe { (*ctx).trace_event(what, frame_idx, closure, at, None) };
    }

    let base = unsafe { (*ctx).frames[frame_idx].base };
    if unsafe { (*ctx).jit.error_flag } == 0 {
        unsafe { (*ctx).jit.panic_error = None };
        unsafe { (*ctx).jit.panic_obj = None };
    }
    let res = unsafe { execute_jit_frame(ctx, jit_fn, closure_ptr, base) };

    if unsafe { std::mem::take(&mut (*ctx).jit.suspended) } != 0 {
        unsafe { (*ctx).jit.error_flag = 0 };
        return Ok(VmValue::null()).into();
    }

    if unsafe { (*ctx).jit.error_flag } != 0 {
        unsafe { (*ctx).jit.error_flag = 0 };
        let thrown = unsafe { (*ctx).jit.native_result };
        let stored_obj = unsafe { (*ctx).jit.panic_obj.take() };
        let stored_val = unsafe { (*ctx).jit.panic_error.take() };
        let (error_val, err_obj) = match stored_val {
            Some(val) if val == thrown => (val, stored_obj),
            Some(_) | None => (thrown, None),
        };
        if unsafe { (*ctx).frames.len() } > depth {
            let frame = unsafe { (*ctx).frames.pop() }.unwrap();
            unsafe { (*ctx).drop_frame_storage(frame.base) };
            unsafe {
                (*ctx)
                    .try_handlers
                    .retain(|h| h.frame_depth <= (*ctx).frames.len());
            }
            if frame.awaited && unsafe { (*ctx).frames.len() } > depth {
                unsafe { (*ctx).reject_awaiter(error_val) };
                return VmOutcome::unfinished();
            }
        }
        if unsafe { crate::exec::exceptions::dispatch_to_handler(&mut *ctx, error_val, depth) } {
            return VmOutcome::unfinished();
        }
        if let Some(e) = err_obj {
            return Err(e).into();
        }
        let e = unsafe {
            crate::exec::exceptions::build_thrown_error(
                error_val,
                &(*ctx).heap,
                (*ctx).frames.of_task(),
            )
        };
        return Err(e).into();
    }
    let leave_at = unsafe { std::mem::take(&mut (*ctx).jit.leave_at) };
    if leave_at != 0 {
        unsafe { (*ctx).frames.resume_top_at((leave_at - 1) as usize) };
        return VmOutcome::unfinished();
    }
    unsafe { finish_compiled_frame(ctx, depth, res) }
}

#[allow(dangerous_implicit_autorefs)]
unsafe fn finish_compiled_frame(ctx: *mut ExecCtx, depth: usize, res: VmValue) -> VmOutcome {
    let final_val = match unsafe { (*ctx).complete_return(res) }.into_result() {
        Ok(value) => value,
        Err(err) => {
            return match unsafe {
                crate::exec::exceptions::handle_runtime_error(&mut *ctx, err, depth)
            } {
                Ok(()) => VmOutcome::unfinished(),
                Err(err) => Err(err).into(),
            }
        }
    };

    if unsafe { (*ctx).frames.len() } == depth {
        Ok(final_val).into()
    } else {
        VmOutcome::unfinished()
    }
}
