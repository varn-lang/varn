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

fn hash_whole<H: std::hash::Hasher>(whole: i128, state: &mut H) {
    match i64::try_from(whole) {
        Ok(narrow) => state.write_u64(narrow as u64),
        Err(_) => state.write_i128(whole),
    }
}

impl std::hash::Hash for VmValue {
    /// Values that compare equal hash equal: a whole-number float hashes as the
    /// integer it equals, and `-0.0` as `0`.
    #[inline(always)]
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        if self.is_int() {
            return state.write_u64(self.payload);
        }
        if let Some(whole) = self.integral() {
            return hash_whole(whole, state);
        }
        if self.is_f64() {
            let float = self.as_f64();
            if float.fract() == 0.0 && float.abs() < 2f64.powi(100) {
                return hash_whole(float as i128, state);
            }
        }
        self.identity_tag().hash(state);
        self.payload.hash(state);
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
