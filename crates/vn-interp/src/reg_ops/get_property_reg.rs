use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::exec::ops::get_property::PropRead;
use vn_vm::value::VmValue;

pub(crate) fn exec_get_property_reg(
    cx: &mut ExecCtx,
    obj: VmValue,
    name_idx: usize,
    cs_idx: usize,
    dest: usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
) -> VmResult<bool> {
    match cx.read_property(obj, name_idx, cs_idx, closure)? {
        PropRead::Value(v) => {
            cx.stack.unbox_into_reg(base, dest, v)?;
            Ok(false)
        }
        PropRead::Getter(g) => cx.call_getter_sync(g, obj, dest, base, frame_idx),
    }
}
