use crate::error::VmResult;
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

impl ExecCtx {
    pub fn reg_return(&mut self, base: usize, src: usize) -> VmResult<VmValue> {
        let val = self.stack.box_reg(base, src);
        self.complete_return(val)
    }

    pub(crate) fn complete_return(&mut self, val: VmValue) -> VmResult<VmValue> {
        let returning_frame_idx = self.frames.len() - 1;
        let final_val =
            crate::exec::frame_ctrl::resolve_constructor_return(self, returning_frame_idx, val);
        let return_reg = self.frames[returning_frame_idx].return_reg;
        if return_reg != crate::frame::CallFrame::NO_RETURN_REG && returning_frame_idx > 0 {
            self.store_call_result(returning_frame_idx - 1, return_reg as usize, final_val)?;
        }
        let returning = &self.frames[returning_frame_idx];
        let base = returning.base;
        let proto = &returning.closure().proto;
        let module_source = (proto.name.as_deref() == Some("<module>")
            && !proto.chunk.source_file.is_empty())
        .then(|| proto.chunk.source_file.to_string());
        self.frames.discard_top();
        self.drop_frame_storage(base);

        if let Some(source_file) = module_source {
            let module_exports = self.modules.exports.remove(&returning_frame_idx);
            let cached = module_exports.unwrap_or(final_val);
            let module_id = vn_core::ModuleId::from_canonical_str(&source_file);
            unsafe { &mut *self.modules.table.get() }.insert(module_id, cached);
        }

        Ok(final_val)
    }

    pub fn store_call_result(
        &mut self,
        frame_idx: usize,
        dest: usize,
        value: VmValue,
    ) -> VmResult<()> {
        let caller = &self.frames[frame_idx];
        let base = caller.base;
        let kind = caller
            .closure()
            .proto
            .register_meta
            .get(dest)
            .map(|meta| meta.kind)
            .unwrap_or_default();
        let value = match kind.checked_conversion() {
            Some(conv) => crate::exec::convert::convert(conv, value, &mut self.heap)?,
            None => value,
        };
        self.stack.unbox_into_reg(base, dest, value)
    }

    pub fn exec_kind_of(&self, v: VmValue) -> &'static str {
        crate::exec::advanced::kind_of_val(v, &self.heap)
    }
}
