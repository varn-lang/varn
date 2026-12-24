use std::rc::Rc;

use crate::exec::ctx::ExecCtx;
use crate::frame::CallFrame;
use crate::task::LazyTask;

pub(crate) fn mount(ctx: &mut ExecCtx, task: &LazyTask, return_reg: u16) {
    let alloc = ctx.stack.push_frame(&task.closure.proto);
    task.args.move_into(&mut ctx.stack, alloc);
    let mut frame = CallFrame::new_owned(Rc::clone(&task.closure), alloc);
    frame.current_class.clone_from(&task.current_class);
    frame.return_reg = return_reg;
    frame.awaited = return_reg != CallFrame::NO_RETURN_REG;
    ctx.frames.push(frame);
}
