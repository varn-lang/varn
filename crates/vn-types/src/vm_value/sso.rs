use super::*;

impl VmValue {
    #[inline(always)]
    pub fn try_from_sso(s: &str) -> Option<Self> {
        let b = s.as_bytes();
        if b.len() > SSO_MAX_LEN {
            return None;
        }
        let (low, high) = b.split_at(b.len().min(8));
        Some(Self {
            tag: KIND_SSO
                | ((b.len() as u64) << SSO_LEN_SHIFT)
                | (pack_word(high) << SSO_TEXT_SHIFT),
            payload: pack_word(low),
        })
    }

    #[inline(always)]
    pub fn from_sso_bits(len: usize, text: u128) -> Self {
        Self {
            tag: KIND_SSO
                | ((len as u64) << SSO_LEN_SHIFT)
                | (((text >> 64) as u64) << SSO_TEXT_SHIFT),
            payload: text as u64,
        }
    }

    #[inline(always)]
    pub fn sso_eq_bytes(self, bytes: &[u8]) -> bool {
        let len = self.sso_len();
        if bytes.len() != len {
            return false;
        }
        let mut buf = [0u8; SSO_MAX_LEN];
        self.sso_copy_bytes(&mut buf);
        &buf[..len] == bytes
    }
}
