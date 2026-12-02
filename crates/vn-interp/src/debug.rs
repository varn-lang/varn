use std::rc::Rc;
use vn_vm::exec::VmSuspend;

pub(crate) fn check_break(
    ctx: &mut vn_vm::exec::ExecCtx,
    closure: &vn_vm::closure::VmClosure,
    frame_idx: usize,
    ip: usize,
) -> bool {
    let proto_ptr = Rc::as_ptr(&closure.proto) as usize;
    let here = (proto_ptr, ip);
    let Some(session) = ctx.debug.as_deref_mut() else {
        return false;
    };
    if session.skip == Some(here) {
        session.skip = None;
        return false;
    }
    if let Some(table) = session.breaks.as_ref()
        && table.contains_key(&(proto_ptr, ip))
    {
        ctx.frames[frame_idx].ip = ip;
        ctx.vm_suspend = Some(VmSuspend::DebugBreak);
        return true;
    }
    if let Some(step) = session.step.as_ref() {
        let step = *step;
        let line = closure.proto.chunk.lines.get_line(ip);
        let depth = ctx.frames.len();
        if step.should_stop(depth, line) {
            ctx.frames[frame_idx].ip = ip;
            ctx.vm_suspend = Some(VmSuspend::DebugBreak);
            if let Some(session) = ctx.debug.as_deref_mut() {
                session.step = None;
            }
            return true;
        }
    }
    false
}
