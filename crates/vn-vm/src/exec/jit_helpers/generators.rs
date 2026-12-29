use super::construct::jit_propagate_error;
use crate::exec::ctx::ExecCtx;
use crate::generator::Entry;
use crate::value::VmValue;

#[vn_macros::jit_slow(field = "generator_enter")]
pub(crate) extern "C" fn jit_generator_enter(
    ctx: *mut ExecCtx,
    gen_tag: u64,
    gen_payload: u64,
    out: *mut usize,
) -> usize {
    unsafe {
        let ctx_ref = &mut *ctx;
        let receiver = VmValue::from_raw_parts(gen_tag, gen_payload);
        let Some(state) = ctx_ref.heap.generator_of(receiver) else {
            jit_propagate_error(
                ctx_ref,
                crate::error::RuntimeError::new("generator.next: invalid receiver"),
            );
            return 0;
        };
        let result = if state.is_async {
            Ok(ctx_ref.step_generator_task(&state))
        } else {
            match ctx_ref.enter_generator(&state) {
                Ok(Entry::Done(v)) => Ok(v),
                Ok(Entry::Mounted(depth)) => match ctx_ref.compiled_generator(depth) {
                    Some(entry) => {
                        let frame = &ctx_ref.frames[depth];
                        out.write(std::rc::Rc::as_ptr(&frame.closure) as usize);
                        out.add(1).write(frame.base);
                        return entry;
                    }
                    None => ctx_ref.run_generator(depth),
                },
                Err(e) => Err(e),
            }
        };
        match result {
            Ok(v) => ctx_ref.jit.native_result = v,
            Err(e) => jit_propagate_error(ctx_ref, e),
        }
        0
    }
}

#[vn_macros::jit_slow(field = "generator_leave")]
pub(crate) extern "C" fn jit_generator_leave(ctx: *mut ExecCtx, tag: u64, payload: u64) {
    unsafe {
        let ctx_ref = &mut *ctx;
        let depth = ctx_ref.frames.len() - 1;
        if ctx_ref.jit.error_flag != 0 {
            ctx_ref.abandon_generator(depth);
            return;
        }
        let returned = VmValue::from_raw_parts(tag, payload);
        match ctx_ref.leave_generator(depth, returned) {
            Ok(v) => ctx_ref.jit.native_result = v,
            Err(e) => jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "generator_settle")]
pub(crate) extern "C" fn jit_generator_settle(ctx: *mut ExecCtx, tag: u64, payload: u64) {
    unsafe {
        let ctx_ref = &mut *ctx;
        if ctx_ref.jit.error_flag != 0 {
            ctx_ref.fail_generator();
            return;
        }
        match ctx_ref.settle_generator(VmValue::from_raw_parts(tag, payload)) {
            Ok(v) => ctx_ref.jit.native_result = v,
            Err(e) => jit_propagate_error(ctx_ref, e),
        }
    }
}

#[vn_macros::jit_slow(field = "generator_save")]
pub(crate) extern "C" fn jit_generator_save(ctx: *mut ExecCtx) {
    unsafe { (*ctx).save_generator_homes() }
}

#[vn_macros::jit_slow(field = "generator_restore")]
pub(crate) extern "C" fn jit_generator_restore(ctx: *mut ExecCtx) {
    unsafe {
        let ctx_ref = &mut *ctx;
        if let Err(e) = ctx_ref.restore_generator_homes() {
            jit_propagate_error(ctx_ref, e);
        }
    }
}
