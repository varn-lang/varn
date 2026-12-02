use vn_types::UpvalueSource;
use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

use super::ObjectFlow;
use crate::hi;
use crate::lo;

#[inline(always)]
pub(crate) fn exec_make_closure(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    closure: &VmClosure,
) -> VmResult<ObjectFlow> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    let proto_idx = vn_vm::exec::fetch::peek_word_at(code, *ip, 1) as usize;
    let (dest, uv_count) = (hi(w1), lo(w1));
    let descs = &code[*ip + 2..*ip + 2 + uv_count];
    *ip += 2 + uv_count;
    let upvalues = descs.iter().map(|&w| UpvalueSource::from_bytecode(w));
    let val = cx.make_closure(closure, proto_idx, base, upvalues)?;
    cx.stack.unbox_into_reg(base, dest, val)?;
    Ok(ObjectFlow::ContinueInstruction)
}
