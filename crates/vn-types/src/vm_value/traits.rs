use std::fmt;

use super::{VmValue, SSO_MAX_LEN};

impl PartialEq for VmValue {
    #[inline(always)]
    fn eq(&self, other: &Self) -> bool {
        if self.bits_eq(*other) {
            return true;
        }
        let numeric = |value: &Self| {
            matches!(
                value.kind(),
                super::KIND_INT | super::KIND_U64 | super::KIND_FLOAT
            )
        };
        let same_whole = self.kind() == other.kind() && self.integral_kind();
        !same_whole && numeric(self) && numeric(other) && self.equals_number(*other)
    }
}

impl VmValue {
    #[inline(always)]
    fn integral_kind(self) -> bool {
        matches!(self.kind(), super::KIND_INT | super::KIND_U64)
    }

    #[inline(never)]
    fn equals_number(self, other: Self) -> bool {
        match (self.integral(), other.integral()) {
            (Some(left), Some(right)) => left == right,
            (Some(whole), None) if other.is_f64() => whole_equals_float(whole, other.as_f64()),
            (None, Some(whole)) if self.is_f64() => whole_equals_float(whole, self.as_f64()),
            _ => self.is_f64() && other.is_f64() && self.as_f64() == other.as_f64(),
        }
    }
}

impl Eq for VmValue {}

/// An integer equals a float only when the float is that exact whole number:
/// comparing both as `f64` would make every pair of integers above 2^53 that
/// round to the same double look equal.
fn whole_equals_float(whole: i128, float: f64) -> bool {
    float.fract() == 0.0 && float.abs() < 2f64.powi(100) && float as i128 == whole
}

impl VmValue {
    pub const TAG_OFF: usize = std::mem::offset_of!(Self, tag);
    pub const PAYLOAD_OFF: usize = std::mem::offset_of!(Self, payload);
    pub const IDENTITY_MULTIPLIER: u64 = 0xD6E8_FEB8_6659_FD93;

    /// Values that compare equal hash equal: a whole-number float hashes as the
    /// integer it equals, and `-0.0` as `0`.
    #[inline(always)]
    pub fn hash_word(self) -> u64 {
        if self.integral_kind() {
            return self.payload;
        }
        if self.is_f64()
            && let Some(whole) = whole_word(self.as_f64())
        {
            return whole;
        }
        self.payload ^ self.identity_tag().wrapping_mul(Self::IDENTITY_MULTIPLIER)
    }
}

fn whole_word(float: f64) -> Option<u64> {
    if float.fract() != 0.0 {
        None
    } else if float >= -(2f64.powi(63)) && float < 2f64.powi(63) {
        Some(float as i64 as u64)
    } else if (2f64.powi(63)..2f64.powi(64)).contains(&float) {
        Some(float as u64)
    } else {
        None
    }
}

impl std::hash::Hash for VmValue {
    #[inline(always)]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u64(self.hash_word());
    }
}

impl fmt::Debug for VmValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_f64() {
            write!(f, "f64({})", self.as_f64())
        } else if self.is_int() {
            write!(f, "i64({})", self.as_int())
        } else if self.is_bool() {
            write!(f, "bool({})", self.as_bool())
        } else if self.is_null() {
            write!(f, "null")
        } else if self.is_sso() {
            let mut buf = [0u8; SSO_MAX_LEN];
            let s = self.sso_as_str(&mut buf);
            write!(f, "sso({:?})", s)
        } else if self.is_heap() {
            write!(f, "heap[{:#x}]", self.as_heap().addr())
        } else if self.is_ic_miss() {
            write!(f, "<ic-miss>")
        } else {
            write!(
                f,
                "unknown(tag=0x{:016x}, payload=0x{:016x})",
                self.tag, self.payload
            )
        }
    }
}

impl fmt::Display for VmValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}
