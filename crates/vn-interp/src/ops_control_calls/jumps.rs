use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

use super::ControlCallFlow;
use crate::lo;

#[inline(always)]
pub(crate) fn note_backedge(
    cx: &mut ExecCtx,
    header_ip: usize,
    frame_idx: usize,
    closure: &VmClosure,
) -> bool {
    if !cx.engine.tiering.tiers() {
        return false;
    }
    let proto = &closure.proto;
    let n = proto.backedge_count.get().wrapping_add(1);
    if n < cx.settings.osr_backedges {
        proto.backedge_count.set(n);
        return false;
    }

    proto.backedge_count.set(0);
    request_osr(cx, header_ip, frame_idx, closure)
}

#[cold]
#[inline(never)]
fn request_osr(cx: &mut ExecCtx, header_ip: usize, frame_idx: usize, closure: &VmClosure) -> bool {
    let proto = &closure.proto;
    let Some(unit) = proto.osr_unit(header_ip) else {
        if proto.mir.get().is_some() {
            proto
                .backedge_count
                .set(cx.settings.osr_backedges.saturating_sub(1));
        }
        return false;
    };
    if matches!(
        proto.osr_lookup(unit, vn_vm::clif_link::current_epoch()),
        vn_types::OsrLookup::Unavailable
    ) {
        return false;
    }

    debug_assert_eq!(frame_idx, cx.frames.len() - 1);
    cx.frames[frame_idx].ip = header_ip;
    cx.jit.osr_request = Some(vn_types::mir::OsrRequest { ip: header_ip });
    true
}

#[inline(always)]
pub(crate) fn exec_jump(code: &[u16], ip: &mut usize) -> VmResult<ControlCallFlow> {
    let offset = ((vn_vm::exec::fetch::peek_word(code, *ip) as u32) << 16
        | vn_vm::exec::fetch::peek_word_at(code, *ip, 1) as u32) as usize;
    *ip += 2;
    *ip += offset;
    Ok(ControlCallFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_loop(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    frame_idx: usize,
    closure: &VmClosure,
) -> VmResult<ControlCallFlow> {
    let offset = ((vn_vm::exec::fetch::peek_word(code, *ip) as u32) << 16
        | vn_vm::exec::fetch::peek_word_at(code, *ip, 1) as u32) as usize;
    *ip += 2;
    *ip -= offset;
    cx.frames[frame_idx].ip = *ip;

    cx.gc_backedge_safepoint();
    if note_backedge(cx, *ip, frame_idx, closure) {
        return Ok(ControlCallFlow::ContinueFrame);
    }
    Ok(ControlCallFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_jump_if_false(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ControlCallFlow> {
    let offset = ((vn_vm::exec::fetch::peek_word(code, *ip) as u32) << 16
        | vn_vm::exec::fetch::peek_word_at(code, *ip, 1) as u32) as usize;
    *ip += 2;
    let cond = cx.stack.box_reg(base, first_reg);
    if !cond.as_bool() {
        *ip += offset;
    }
    Ok(ControlCallFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_jump_if_true(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<ControlCallFlow> {
    let offset = ((vn_vm::exec::fetch::peek_word(code, *ip) as u32) << 16
        | vn_vm::exec::fetch::peek_word_at(code, *ip, 1) as u32) as usize;
    *ip += 2;
    let cond = cx.stack.box_reg(base, first_reg);
    if cond.as_bool() {
        *ip += offset;
    }
    Ok(ControlCallFlow::ContinueInstruction)
}

#[inline(always)]
pub(crate) fn exec_return(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    depth: usize,
) -> VmResult<ControlCallFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    let src = lo(w1);
    let res = cx.reg_return(base, src)?;
    if cx.frames.len() == depth {
        Ok(ControlCallFlow::Return(res))
    } else {
        Ok(ControlCallFlow::ContinueFrame)
    }
}
