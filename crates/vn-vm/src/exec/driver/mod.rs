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
            e.trace = crate::exec::exceptions::collect_frames(&self.frames);
        }
        e
    }

    pub(crate) fn run_until_inner(&mut self, depth: usize) -> VmOutcome {
        let _link = crate::clif_link::CtxGuard::enter(self as *const ExecCtx);
        let driver = self.engine.driver;
        driver.run_frames(self, depth)
    }
}
