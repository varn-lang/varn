use super::{frame_entry, FrameDriver};
use crate::error::{RuntimeError, VmResult};
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

pub struct NativeDriver;

pub static NATIVE_DRIVER: NativeDriver = NativeDriver;

impl FrameDriver for NativeDriver {
    #[allow(dangerous_implicit_autorefs)]
    unsafe fn run_frames(&self, ctx: *mut ExecCtx, depth: usize) -> VmResult<VmValue> {
        while unsafe { (*ctx).frames.len() } > depth {
            let frame_idx = unsafe { (*ctx).frames.len() } - 1;
            let closure_ptr: *const crate::closure::VmClosure =
                unsafe { (*ctx).frames[frame_idx].closure_ptr };
            let closure = unsafe { &*closure_ptr };
            match unsafe { frame_entry::enter(ctx, closure_ptr, closure, frame_idx, depth) } {
                frame_entry::Entry::Interpret => {
                    return Err(RuntimeError::new(
                        "native driver: the frame has no native entry and this runtime carries no interpreter",
                    ));
                }
                frame_entry::Entry::NextFrame => {}
                frame_entry::Entry::Done(result) => return result,
            }
        }
        Ok(VmValue::null())
    }
}
