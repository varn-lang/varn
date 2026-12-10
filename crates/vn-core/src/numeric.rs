pub const INT_MAX: i64 = i64::MAX;
pub const INT_MIN: i64 = i64::MIN;

#[inline(always)]
pub fn checked_int(v: i64) -> Option<i64> {
    Some(v)
}

#[inline(always)]
pub fn add_int(a: i64, b: i64) -> Option<i64> {
    a.checked_add(b)
}

#[inline(always)]
pub fn sub_int(a: i64, b: i64) -> Option<i64> {
    a.checked_sub(b)
}

#[inline(always)]
pub fn mul_int(a: i64, b: i64) -> Option<i64> {
    a.checked_mul(b)
}

#[inline(always)]
pub fn pow_int(a: i64, e: u64) -> Option<i64> {
    match a {
        0 => Some(i64::from(e == 0)),
        1 => Some(1),
        -1 => Some(if e.is_multiple_of(2) { 1 } else { -1 }),
        _ => u32::try_from(e).ok().and_then(|e| a.checked_pow(e)),
    }
}

#[inline]
pub const fn capped_exponent(e: u64) -> u32 {
    if e < 128 {
        e as u32
    } else {
        128 + (e % 2) as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum U64Fault {
    DivisionByZero,
    Overflow,
    ShiftAmount,
    NotNumeric,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum U64Outcome {
    Value(u64),
    Test(bool),
}

#[inline]
pub fn u64_binary(op: crate::BinOp, a: u64, b: u64) -> Result<U64Outcome, U64Fault> {
    use crate::BinOp;
    use U64Outcome::{Test, Value};
    let checked = |r: Option<u64>| r.map(Value).ok_or(U64Fault::Overflow);
    let divided = |r: Option<u64>| r.map(Value).ok_or(U64Fault::DivisionByZero);
    let amount = || {
        u32::try_from(b)
            .ok()
            .filter(|n| i64::from(*n) <= SHIFT_MAX)
            .ok_or(U64Fault::ShiftAmount)
    };
    match op {
        BinOp::Add => checked(a.checked_add(b)),
        BinOp::Sub => checked(a.checked_sub(b)),
        BinOp::Mul => checked(a.checked_mul(b)),
        BinOp::Div => divided(a.checked_div(b)),
        BinOp::Mod => divided(a.checked_rem(b)),
        BinOp::Pow => checked(a.checked_pow(capped_exponent(b))),
        BinOp::Eq => Ok(Test(a == b)),
        BinOp::Ne => Ok(Test(a != b)),
        BinOp::Lt => Ok(Test(a < b)),
        BinOp::Le => Ok(Test(a <= b)),
        BinOp::Gt => Ok(Test(a > b)),
        BinOp::Ge => Ok(Test(a >= b)),
        BinOp::BitAnd => Ok(Value(a & b)),
        BinOp::BitOr => Ok(Value(a | b)),
        BinOp::BitXor => Ok(Value(a ^ b)),
        BinOp::Shl => Ok(Value(a << amount()?)),
        BinOp::Shr | BinOp::Ushr => Ok(Value(a >> amount()?)),
        BinOp::In => Err(U64Fault::NotNumeric),
    }
}

pub const FIXED_MAX_DIGITS: i64 = 100;

pub fn fixed_digits(digits: Option<i64>) -> Option<usize> {
    let d = digits.unwrap_or(0);
    if (0..=FIXED_MAX_DIGITS).contains(&d) {
        Some(d as usize)
    } else {
        None
    }
}

pub fn float_to_fixed(x: f64, digits: usize) -> String {
    if !x.is_finite() {
        return crate::float_to_string(x);
    }
    let exact = format!("{:.1100}", x.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((exact.as_str(), ""));
    let mut kept: Vec<u8> = whole.bytes().chain(fraction.bytes().take(digits)).collect();
    let round_up = fraction.as_bytes().get(digits).is_some_and(|d| *d >= b'5');
    if round_up {
        let mut at = kept.len();
        loop {
            if at == 0 {
                kept.insert(0, b'1');
                break;
            }
            at -= 1;
            if kept[at] == b'9' {
                kept[at] = b'0';
            } else {
                kept[at] += 1;
                break;
            }
        }
    }
    let point = kept.len() - digits;
    let (int_part, frac_part) = kept.split_at(point);
    let mut out = String::new();
    if x.is_sign_negative() && x != 0.0 {
        out.push('-');
    }
    out.push_str(std::str::from_utf8(int_part).unwrap_or("0"));
    if digits > 0 {
        out.push('.');
        out.push_str(std::str::from_utf8(frac_part).unwrap_or(""));
    }
    out
}

pub const MAX_ALLOC_BYTES: usize = 1 << 31;

pub const MAX_STR_BYTES: usize = 1 << 29;

pub const MAX_ARRAY_LEN: usize = 1 << 28;

pub fn clamp_index(index: i64, len: usize) -> usize {
    if index < 0 {
        usize::try_from(index.saturating_add(len as i64)).unwrap_or(0)
    } else {
        usize::try_from(index).map_or(len, |i| i.min(len))
    }
}

pub fn slice_bounds(len: usize, start: Option<i64>, end: Option<i64>) -> (usize, usize) {
    let from = clamp_index(start.unwrap_or(0), len);
    let to = clamp_index(end.unwrap_or(len as i64), len).max(from);
    (from, to)
}

#[inline]
pub fn fmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() {
            b
        } else {
            a
        }
    } else if a > b {
        a
    } else {
        b
    }
}

#[inline]
pub fn fmin(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() {
            a
        } else {
            b
        }
    } else if a < b {
        a
    } else {
        b
    }
}

#[inline]
pub fn fsign(x: f64) -> f64 {
    if x.is_nan() || x == 0.0 {
        x
    } else if x > 0.0 {
        1.0
    } else {
        -1.0
    }
}

#[inline(always)]
pub fn neg_int(a: i64) -> Option<i64> {
    a.checked_neg()
}

pub const SHIFT_MAX: i64 = 63;

#[inline(always)]
pub fn shl_int(a: i64, n: i64) -> Option<i64> {
    u32::try_from(n).ok().and_then(|n| a.checked_shl(n))
}

#[inline(always)]
pub fn shr_int(a: i64, n: i64) -> Option<i64> {
    u32::try_from(n).ok().and_then(|n| a.checked_shr(n))
}

#[inline(always)]
pub fn ushr_int(a: i64, n: i64) -> Option<i64> {
    u32::try_from(n)
        .ok()
        .and_then(|n| (a as u64).checked_shr(n))
        .map(|r| r as i64)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntDivFault {
    DivisionByZero,
    Overflow,
}

#[inline(always)]
pub fn div_int(a: i64, b: i64) -> Result<i64, IntDivFault> {
    if b == 0 {
        return Err(IntDivFault::DivisionByZero);
    }
    a.checked_div(b).ok_or(IntDivFault::Overflow)
}

#[inline(always)]
pub fn rem_int(a: i64, b: i64) -> Result<i64, IntDivFault> {
    if b == 0 {
        return Err(IntDivFault::DivisionByZero);
    }
    Ok(a.wrapping_rem(b))
}

pub fn floor_div_int(a: i64, b: i64) -> Result<i64, IntDivFault> {
    let q = div_int(a, b)?;
    let inexact = a.wrapping_rem(b) != 0;
    Ok(if inexact && ((a < 0) != (b < 0)) {
        q - 1
    } else {
        q
    })
}

pub fn ceil_div_int(a: i64, b: i64) -> Result<i64, IntDivFault> {
    let q = div_int(a, b)?;
    let inexact = a.wrapping_rem(b) != 0;
    Ok(if inexact && ((a < 0) == (b < 0)) {
        q + 1
    } else {
        q
    })
}

pub fn mod_int(a: i64, b: i64) -> Result<i64, IntDivFault> {
    if b == 0 {
        return Err(IntDivFault::DivisionByZero);
    }
    Ok(a.wrapping_rem_euclid(b))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericOperand {
    Num(crate::NumKind),
    Decimal,
    BigInt,
}

pub fn binary_operand_kind(
    l: Option<NumericOperand>,
    r: Option<NumericOperand>,
) -> Option<NumericOperand> {
    use NumericOperand::*;
    match (l?, r?) {
        (Num(a), Num(b)) => (a == b).then_some(Num(a)),
        (Decimal, Decimal) => Some(Decimal),
        (BigInt, BigInt) => Some(BigInt),
        (Num(_), Decimal)
        | (Num(_), BigInt)
        | (Decimal, Num(_))
        | (Decimal, BigInt)
        | (BigInt, Num(_))
        | (BigInt, Decimal) => None,
    }
}

pub fn write_float<W: std::fmt::Write + ?Sized>(out: &mut W, f: f64) -> std::fmt::Result {
    if f.is_nan() {
        return out.write_str("NaN");
    }
    if f.is_infinite() {
        return out.write_str(if f > 0.0 { "Infinity" } else { "-Infinity" });
    }
    if f.is_sign_negative() {
        out.write_char('-')?;
    }
    if f == 0.0 {
        return out.write_str("0.0");
    }
    let magnitude = f.abs();
    let mut buffer = ryu::Buffer::new();
    let shortest = buffer.format_finite(magnitude);
    let (mantissa, scale) = match shortest.split_once('e') {
        Some((mantissa, scale)) => (mantissa, scale.parse().unwrap_or(0)),
        None => (shortest, 0i32),
    };
    let point = mantissa.find('.').unwrap_or(mantissa.len());
    let mut joined = [0u8; 32];
    let mut length = 0;
    for byte in mantissa.bytes().filter(u8::is_ascii_digit) {
        joined[length] = byte;
        length += 1;
    }
    let first = joined[..length]
        .iter()
        .position(|&d| d != b'0')
        .unwrap_or(0);
    let last = joined[..length]
        .iter()
        .rposition(|&d| d != b'0')
        .unwrap_or(0);
    let digits = std::str::from_utf8(&joined[first..=last]).map_err(|_| std::fmt::Error)?;
    let exponent = point as i32 - 1 - first as i32 + scale;

    if !(1e-6..1e21).contains(&magnitude) {
        out.write_str(&digits[..1])?;
        if digits.len() > 1 {
            out.write_char('.')?;
            out.write_str(&digits[1..])?;
        }
        return write!(out, "e{exponent}");
    }
    if exponent < 0 {
        out.write_str("0.")?;
        for _ in 0..(-exponent - 1) {
            out.write_char('0')?;
        }
        return out.write_str(digits);
    }
    let whole = exponent as usize + 1;
    if digits.len() <= whole {
        out.write_str(digits)?;
        for _ in 0..(whole - digits.len()) {
            out.write_char('0')?;
        }
        return out.write_str(".0");
    }
    out.write_str(&digits[..whole])?;
    out.write_char('.')?;
    out.write_str(&digits[whole..])
}

pub fn float_to_string(f: f64) -> String {
    let mut text = String::with_capacity(24);
    let _ = write_float(&mut text, f);
    text
}
