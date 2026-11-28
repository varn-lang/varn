use crate::closure::VmClosure;
use crate::error::{RuntimeError, VmResult};
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;

impl ExecCtx {
    #[inline(always)]
    pub(in crate::exec::dispatch) fn exec_get_fixed_field(
        &mut self,
        obj: VmValue,
        slot: usize,
        offset: u16,
        tag: u8,
    ) -> VmResult<VmValue> {
        if let vn_core::FieldAccess::Compact(kind) = vn_core::FieldAccess::decode(tag)
            && let Ok(v) =
                crate::exec::props::get_fixed_field_at(obj, offset as u32, kind, &self.heap)
        {
            return Ok(v);
        }

        crate::exec::props::get_fixed_field(obj, slot, &mut self.heap)
    }

    #[inline(always)]
    pub(in crate::exec::dispatch) fn exec_set_fixed_field(
        &mut self,
        obj: VmValue,
        slot: usize,
        offset: u16,
        tag: u8,
        val: VmValue,
    ) -> VmResult<()> {
        if let vn_core::FieldAccess::Compact(kind) = vn_core::FieldAccess::decode(tag)
            && crate::exec::props::set_fixed_field_at(obj, offset as u32, kind, val, &mut self.heap)
                .is_ok()
        {
            return Ok(());
        }
        crate::exec::props::set_fixed_field(obj, slot, val, &mut self.heap)
    }

    pub(in crate::exec::dispatch) fn exec_get_super_reg(
        &mut self,
        this_val: VmValue,
        name_idx: usize,
        frame_idx: usize,
        closure: &VmClosure,
    ) -> VmResult<VmValue> {
        let name_nv = closure.constants[name_idx];
        let name = self
            .heap
            .str_val(name_nv)
            .ok_or_else(|| RuntimeError::new("GetSuper: non-string const"))?;

        let receiver = crate::exec::props::get_class(this_val, &self.heap);
        let cls = crate::exec::class::home_class(receiver.clone(), closure, &self.heap)
            .or_else(|| self.frames[frame_idx].current_class.clone())
            .or(receiver)
            .ok_or_else(|| RuntimeError::new("GetSuper: 'this' has no class"))?;
        crate::exec::class::op_get_super(cls, &name, this_val, &mut self.heap)
    }

    pub(in crate::exec::dispatch) fn exec_get_super_slot_reg(
        &mut self,
        this_val: VmValue,
        slot: usize,
        frame_idx: usize,
        closure: &VmClosure,
    ) -> VmResult<VmValue> {
        let receiver = crate::exec::props::get_class(this_val, &self.heap);
        let cls = crate::exec::class::home_class(receiver.clone(), closure, &self.heap)
            .or_else(|| self.frames[frame_idx].current_class.clone())
            .or(receiver)
            .ok_or_else(|| RuntimeError::new("GetSuperSlot: 'this' has no class"))?;
        crate::exec::class::op_get_super_slot(cls, slot, this_val, &mut self.heap)
    }

    pub(in crate::exec::dispatch) fn exec_assert_not_null(&self, v: VmValue) -> VmResult<()> {
        crate::exec::advanced::assert_not_null(v)
    }

    pub(in crate::exec::dispatch) fn exec_get_index(
        &mut self,
        obj: VmValue,
        key_nv: VmValue,
    ) -> VmResult<VmValue> {
        let key_nv = self.canonical_key(key_nv);
        crate::exec::collections::get_index(obj, key_nv, &mut self.heap)
    }

    #[inline(always)]
    pub(in crate::exec::dispatch) fn exec_array_get_index(
        &mut self,
        obj: VmValue,
        key_nv: VmValue,
    ) -> VmResult<VmValue> {
        crate::exec::collections::array_get_index(obj, key_nv, &mut self.heap)
    }

    #[inline(always)]
    pub(in crate::exec::dispatch) fn exec_bytes_get_index(
        &mut self,
        obj: VmValue,
        key_nv: VmValue,
    ) -> VmResult<VmValue> {
        crate::exec::collections::bytes_get_index(obj, key_nv, &mut self.heap)
    }

    pub(in crate::exec::dispatch) fn exec_set_index(
        &mut self,
        obj: VmValue,
        idx: VmValue,
        val: VmValue,
    ) -> VmResult<()> {
        let idx = self.canonical_key(idx);
        crate::exec::collections::set_index(obj, idx, val, &mut self.heap)
    }

    #[inline(always)]
    pub(in crate::exec::dispatch) fn exec_array_set_index(
        &mut self,
        obj: VmValue,
        idx: VmValue,
        val: VmValue,
    ) -> VmResult<()> {
        crate::exec::collections::array_set_index(obj, idx, val, &mut self.heap)
    }

    #[inline(always)]
    pub(in crate::exec::dispatch) fn exec_bytes_set_index(
        &mut self,
        obj: VmValue,
        idx: VmValue,
        val: VmValue,
    ) -> VmResult<()> {
        crate::exec::collections::bytes_set_index(obj, idx, val, &mut self.heap)
    }

    #[inline(always)]
    pub(in crate::exec::dispatch) fn exec_map_get_index(
        &mut self,
        obj: VmValue,
        key_nv: VmValue,
    ) -> VmResult<VmValue> {
        let key_nv = self.canonical_key(key_nv);
        crate::exec::collections::map_get_index(obj, key_nv, &mut self.heap)
    }

    #[inline(always)]
    pub(in crate::exec::dispatch) fn exec_map_set_index(
        &mut self,
        obj: VmValue,
        idx: VmValue,
        val: VmValue,
    ) -> VmResult<()> {
        let idx = self.canonical_key(idx);
        crate::exec::collections::map_set_index(obj, idx, val, &mut self.heap)
    }
}
