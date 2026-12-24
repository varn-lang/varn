use crate::heap::{ascii_flag, HeapInner, HeapStr, INLINE_STR_CAP};
use crate::value::VmValue;

impl HeapInner {
    #[inline]
    pub(crate) fn alloc_str_inline(
        &mut self,
        bytes: [u8; INLINE_STR_CAP],
        len: usize,
        ascii: bool,
    ) -> VmValue {
        if len <= vn_types::vm_value::SSO_MAX_LEN {
            let mut text = [0u8; 16];
            text[..len].copy_from_slice(&bytes[..len]);
            return VmValue::from_sso_bits(len, u128::from_le_bytes(text));
        }
        self.alloc_str_view(HeapStr::Inline {
            len: len as u8,
            ascii: std::cell::Cell::new(ascii_flag::known(ascii)),
            bytes,
        })
    }
}
