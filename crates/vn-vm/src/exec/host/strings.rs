use super::*;

impl ExecCtx {
    pub(super) fn host_str_sub(
        &mut self,
        base: &vn_types::TextArg<'_>,
        start: usize,
        len: usize,
    ) -> VmValue {
        self.heap.alloc_native_substr(base, start, len)
    }
}
