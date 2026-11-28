pub mod frame_entry;
pub(crate) mod jit_frame;
mod native;
mod returns;

pub use native::{NativeDriver, NATIVE_DRIVER};

use crate::error::VmResult;
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

pub trait FrameDriver: Sync {
    unsafe fn run_frames(&self, ctx: *mut ExecCtx, depth: usize) -> VmResult<VmValue>;
}

impl ExecCtx {
    pub(crate) fn run(&mut self) -> VmResult<VmValue> {
        self.run_until(0)
    }

    pub(crate) fn run_until(&mut self, depth: usize) -> VmResult<VmValue> {
        self.run_until_inner(depth).map_err(|mut e| {
            if e.frames.is_empty() {
                e.frames = crate::exec::exceptions::collect_frames(&self.frames);
            }
            e
        })
    }

    pub(crate) fn run_until_inner(&mut self, depth: usize) -> VmResult<VmValue> {
        let _link = crate::clif_link::CtxGuard::enter(self as *const ExecCtx);
        let driver = self.engine.driver;
        unsafe { driver.run_frames(self as *mut ExecCtx, depth) }
    }
}
