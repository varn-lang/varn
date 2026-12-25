use super::{frame_entry, FrameDriver};
use crate::error::{RuntimeError, VmOutcome};
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

pub struct NativeDriver;

pub static NATIVE_DRIVER: NativeDriver = NativeDriver;

impl FrameDriver for NativeDriver {
    fn run_frames(&self, ctx: &mut ExecCtx, depth: usize) -> VmOutcome {
        while ctx.frames.len() > depth {
            let frame_idx = ctx.frames.len() - 1;
            let closure_rc = ctx.frames[frame_idx].clone_closure();
            match frame_entry::enter(ctx, &closure_rc, frame_idx, depth) {
                frame_entry::Entry::Interpret => {
                    return Err(RuntimeError::new(
                        "native driver: the frame has no native entry and this runtime carries no interpreter",
                    ))
                    .into();
                }
                frame_entry::Entry::NextFrame => {}
                frame_entry::Entry::Done(result) => return result,
            }
        }
        Ok(VmValue::null()).into()
    }
}
