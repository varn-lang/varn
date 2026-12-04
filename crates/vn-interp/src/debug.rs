use std::rc::Rc;
use vn_vm::debug::StopReason;

pub(crate) fn check_break(
    ctx: &mut vn_vm::exec::ExecCtx,
    closure: &vn_vm::closure::VmClosure,
    frame_idx: usize,
    ip: usize,
) {
    let Some(shared) = ctx.debug.clone() else {
        return;
    };
    let (mut debugger, reason) = {
        let mut session = shared.borrow_mut();
        let proto = Rc::as_ptr(&closure.proto) as usize;
        let at_breakpoint = session
            .breaks
            .as_ref()
            .is_some_and(|table| table.contains_key(&(proto, ip)));
        let reason = if at_breakpoint {
            StopReason::Breakpoint
        } else if session.step.is_some_and(|step| {
            step.should_stop(ctx.frames.len(), closure.proto.chunk.lines.get_line(ip))
        }) {
            StopReason::Step
        } else {
            return;
        };
        let Some(debugger) = session.debugger.take() else {
            return;
        };
        session.step = None;
        (debugger, reason)
    };
    ctx.frames[frame_idx].ip = ip;
    debugger.paused(ctx, reason);
    shared.borrow_mut().debugger = Some(debugger);
}
