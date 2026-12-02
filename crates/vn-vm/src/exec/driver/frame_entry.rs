use super::jit_frame;
use crate::closure::VmClosure;
use crate::error::VmResult;
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

pub enum Entry {
    Interpret,
    NextFrame,
    Done(VmResult<VmValue>),
}

#[inline(always)]
pub fn enter(ctx: &mut ExecCtx, closure: &VmClosure, frame_idx: usize, depth: usize) -> Entry {
    let is_first_entry = ctx.frames[frame_idx].ip == 0;

    let pending_osr = ctx.jit.osr_request.take().or_else(|| {
        let ip = ctx.frames[frame_idx].ip;
        let proto = &closure.proto;
        (!is_first_entry
            && (proto.is_async || proto.is_generator)
            && proto.ssa.get().is_some_and(|ssa| ssa.is_resume_entry(ip)))
        .then_some(vn_types::ssa::OsrRequest {
            ip,
            mode: vn_types::ssa::OsrMode::Resume,
        })
    });
    let osr_fn = match pending_osr {
        Some(req) if req.ip == ctx.frames[frame_idx].ip => {
            let jit_on = ctx.engine.tiering.tiers();
            let f = jit_on
                .then(|| closure.osr_jit_fn(req, ctx.engine, &ctx.settings))
                .flatten();
            match (f, req.mode) {
                (Some(f), _) => Some(f),
                (None, vn_types::ssa::OsrMode::Resume) => {
                    if ctx.jit.error_flag != 0 {
                        ctx.jit.error_flag = 0;
                        let thrown = ctx.jit.native_result;
                        match crate::exec::exceptions::raise(ctx, thrown, depth) {
                            Ok(()) => return Entry::NextFrame,
                            Err(err) => return Entry::Done(Err(err)),
                        }
                    } else {
                        None
                    }
                }
            }
        }
        Some(_) | None => None,
    };
    let is_osr = osr_fn.is_some();

    let hot_fn = match osr_fn {
        Some(f) => Some(f),
        None if ctx.engine.tiering.tiers() && is_first_entry => {
            closure.hot_jit_fn(ctx.engine, &ctx.settings)
        }
        None => None,
    };
    if let Some(jit_fn) = hot_fn {
        let ctx_ptr = ctx as *mut ExecCtx;
        let closure_ptr = closure as *const VmClosure;
        let outcome = unsafe {
            jit_frame::run_compiled_frame(
                ctx_ptr,
                jit_fn,
                closure_ptr,
                closure,
                frame_idx,
                depth,
                is_first_entry,
                is_osr,
            )
        };
        return match outcome.into_result() {
            None => Entry::NextFrame,
            Some(result) => Entry::Done(result),
        };
    } else if is_first_entry {
        vn_jit_image::JitStats::bump(&vn_jit_image::JIT_STATS.interp_runs);
    }
    Entry::Interpret
}
