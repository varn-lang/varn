const POW10: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];

const EXACT_MANTISSA: u64 = 1 << 53;

/// Parses a JSON number into the `f64` nearest to its decimal value.
///
/// A mantissa below 2^53 and a power of ten up to 10^22 are both exact in an
/// `f64`, so one division is correctly rounded. Anything else (more digits, a
/// larger exponent) goes through the standard library's correctly rounded
/// parser. A value that does not fit a finite `f64` is rejected.
#[inline(always)]
pub(super) fn fast_parse_f64(s: &[u8]) -> Option<f64> {
    let (negative, digits) = match s.split_first() {
        Some((b'-', rest)) => (true, rest),
        Some(_) => (false, s),
        None => return None,
    };
    let value =
        exact_decimal(digits).or_else(|| std::str::from_utf8(digits).ok()?.parse::<f64>().ok())?;
    if !value.is_finite() {
        return None;
    }
    Some(if negative { -value } else { value })
}

fn exact_decimal(digits: &[u8]) -> Option<f64> {
    let mut mantissa: u64 = 0;
    let mut fraction_len: usize = 0;
    let mut seen_dot = false;
    for &byte in digits {
        match byte {
            b'0'..=b'9' => {
                mantissa = mantissa
                    .checked_mul(10)?
                    .checked_add(u64::from(byte - b'0'))?;
                if mantissa >= EXACT_MANTISSA {
                    return None;
                }
                if seen_dot {
                    fraction_len += 1;
                }
            }
            b'.' if !seen_dot => seen_dot = true,
            _ => return None,
        }
    }
    let power = *POW10.get(fraction_len)?;
    Some(mantissa as f64 / power)
}
