use crate::error::VmResult;
use crate::exec::ctx::ExecCtx;
use crate::heap::HeapObj;
use crate::value::VmValue;
use std::sync::Arc;

impl ExecCtx {
    pub(crate) fn exec_object_rest(
        &mut self,
        obj: VmValue,
        skip_keys: &[Arc<str>],
    ) -> VmResult<VmValue> {
        let owned: Vec<String> = skip_keys.iter().map(|s| s.to_string()).collect();
        crate::exec::collections::object_rest(obj, &owned, &mut self.heap)
    }

    pub(crate) fn exec_object_keys(&mut self, obj: VmValue) -> VmResult<VmValue> {
        crate::exec::collections::object_keys(obj, &mut self.heap)
    }

    pub(crate) fn exec_array_length(&mut self, arr: VmValue) -> VmResult<VmValue> {
        crate::exec::collections::array_length(arr, &self.heap)
    }

    pub(crate) fn exec_bytes_length(&mut self, v: VmValue) -> VmResult<VmValue> {
        crate::exec::collections::bytes_length(v, &self.heap)
    }

    pub(crate) fn exec_array_push(&mut self, arr: VmValue, val: VmValue) -> VmResult<()> {
        crate::exec::collections::array_push(arr, val, &mut self.heap)
    }

    pub(crate) fn exec_array_pop(&mut self, arr: VmValue) -> VmResult<VmValue> {
        crate::exec::collections::array_pop(arr, &mut self.heap)
    }

    pub(crate) fn exec_array_extend(&mut self, arr: VmValue, src: VmValue) -> VmResult<()> {
        crate::exec::collections::array_extend(arr, src, &mut self.heap)
    }

    pub(crate) fn exec_str_length(&mut self, v: VmValue) -> VmResult<VmValue> {
        if v.is_sso() {
            return Ok(VmValue::from_int(v.sso_char_len() as i64));
        }
        if v.is_heap()
            && let Some(HeapObj::Str(s)) = self.heap.get(v.as_heap())
        {
            let len = if s.is_ascii() {
                s.len()
            } else {
                s.chars().count()
            };
            return Ok(VmValue::from_int(len as i64));
        }
        Ok(VmValue::from_int(0))
    }

    pub(crate) fn exec_str_slice(&mut self, s: VmValue, idx: VmValue) -> VmResult<VmValue> {
        let start = idx.as_i32().max(0) as usize;
        if s.is_heap() {
            if let Some(HeapObj::Str(st)) = self.heap.get(s.as_heap()) {
                if st.is_ascii() {
                    let len = st.byte_len();
                    let off = start.min(len);
                    if off == 0 {
                        return Ok(s);
                    }
                    return Ok(self.heap.alloc_str_view_of(s, off, len - off));
                }
                let text = st.as_str();
                let total = text.len();
                let boff = text
                    .char_indices()
                    .nth(start)
                    .map(|(b, _)| b)
                    .unwrap_or(total);
                if boff == 0 {
                    return Ok(s);
                }
                return Ok(self.heap.alloc_str_view_of(s, boff, total - boff));
            }
        } else if s.is_sso() {
            let mut buf = [0u8; vn_types::vm_value::SSO_MAX_LEN];
            let st = s.sso_as_str(&mut buf);
            let start = idx.as_i32().max(0) as usize;
            let sliced: String = st.chars().skip(start).collect();
            return Ok(self.heap.alloc_str(sliced));
        }
        Ok(self.heap.alloc_str(""))
    }
}
