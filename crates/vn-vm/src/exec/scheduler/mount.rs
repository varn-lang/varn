use std::rc::Rc;

use vn_types::ClassObj;

use crate::closure::VmClosure;
use crate::exec::ctx::ExecCtx;
use crate::frame::CallFrame;
use crate::task::LazyTask;
use crate::value::VmValue;

pub(crate) fn mount(ctx: &mut ExecCtx, task: &LazyTask, return_reg: u16) {
    let alloc = ctx.stack.push_frame(&task.closure.proto);
    task.args.move_into(&mut ctx.stack, alloc);
    let (closure, class) = (Rc::clone(&task.closure), task.current_class.clone());
    push_mounted(ctx, closure, class, alloc, return_reg);
}

pub(crate) fn mount_call(
    ctx: &mut ExecCtx,
    closure: Rc<VmClosure>,
    class: Option<Rc<ClassObj>>,
    window: &[VmValue],
    return_reg: u16,
) {
    let alloc = ctx.stack.push_frame(&closure.proto);
    ctx.stack.adopt_values(alloc, 0, window, window.len());
    push_mounted(ctx, closure, class, alloc, return_reg);
}

fn push_mounted(
    ctx: &mut ExecCtx,
    closure: Rc<VmClosure>,
    class: Option<Rc<ClassObj>>,
    alloc: usize,
    return_reg: u16,
) {
    let mut frame = CallFrame::new_owned(closure, alloc);
    frame.current_class = class;
    frame.return_reg = return_reg;
    frame.awaited = return_reg != CallFrame::NO_RETURN_REG;
    ctx.frames.push(frame);
}
