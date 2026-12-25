pub mod frame_entry;
pub(crate) mod jit_frame;
mod native;
mod returns;

pub use native::{NativeDriver, NATIVE_DRIVER};

use crate::error::{RuntimeError, VmOutcome, VmResult};
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

pub trait FrameDriver: Sync {
    fn run_frames(&self, ctx: &mut ExecCtx, depth: usize) -> VmOutcome;
}

impl ExecCtx {
    #[inline(always)]
    pub(crate) fn run(&mut self) -> VmResult<VmValue> {
        self.run_until(0)
    }

    #[inline(always)]
    pub(crate) fn run_until(&mut self, depth: usize) -> VmResult<VmValue> {
        self.run_until_inner(depth)
            .into_result()
            .map_err(|e| self.traced(e))
    }

    #[cold]
    fn traced(&self, mut e: RuntimeError) -> RuntimeError {
        if e.trace.is_empty() {
            e.trace = crate::exec::exceptions::collect_frames(self.frames.of_task());
        }
        e
    }

    pub(crate) fn run_mounted(&mut self, depth: usize) -> VmResult<VmValue> {
        let closure = self.frames[depth].clone_closure();
        let Some(entry) = closure.jit_fn() else {
            return self.run_until(depth);
        };
        let outcome = {
            let _link = crate::clif_link::CtxGuard::enter(self as *const ExecCtx);
            unsafe {
                jit_frame::run_compiled_frame(
                    self, entry, &*closure, &closure, depth, depth, true, false,
                )
            }
        };
        if outcome.is_unfinished() {
            return self.run_until(depth);
        }
        outcome.into_result().map_err(|e| self.traced(e))
    }

    pub(crate) fn run_until_inner(&mut self, depth: usize) -> VmOutcome {
        let _link = crate::clif_link::CtxGuard::enter(self as *const ExecCtx);
        let driver = self.engine.driver;
        driver.run_frames(self, depth)
    }
}
