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
    let reason = {
        let session = shared.borrow();
        let proto = Rc::as_ptr(&closure.proto) as usize;
        let at_breakpoint = session
            .breaks
            .as_ref()
            .is_some_and(|table| table.contains_key(&(proto, ip)));
        if at_breakpoint {
            StopReason::Breakpoint
        } else if session.step.is_some_and(|step| {
            step.should_stop(ctx.frames.len(), closure.proto.chunk.lines.get_line(ip))
        }) {
            StopReason::Step
        } else {
            return;
        }
    };
    ctx.frames[frame_idx].ip = ip;
    ctx.pause_debugger(reason);
}
