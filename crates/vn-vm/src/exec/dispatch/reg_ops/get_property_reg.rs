use crate::closure::VmClosure;
use crate::error::VmResult;
use crate::exec::ctx::ExecCtx;
use crate::exec::ops::get_property::PropRead;
use crate::value::VmValue;

impl ExecCtx {
    pub(crate) fn exec_get_property_reg(
        &mut self,
        obj: VmValue,
        name_idx: usize,
        cs_idx: usize,
        dest: usize,
        base: usize,
        frame_idx: usize,
        closure: &VmClosure,
    ) -> VmResult<bool> {
        match self.read_property(obj, name_idx, cs_idx, closure)? {
            PropRead::Value(v) => {
                self.stack.unbox_into_reg(base, dest, v)?;
                Ok(false)
            }
            PropRead::Getter(g) => self.call_getter_sync(g, obj, dest, base, frame_idx),
        }
    }
}
