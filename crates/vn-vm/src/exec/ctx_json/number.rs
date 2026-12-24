const POW10: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];

const EXACT_MANTISSA: u64 = 1 << 53;

/// Divides a decimal mantissa by its power of ten.
///
/// A mantissa below 2^53 and a power of ten up to 10^22 are both exact in an
/// `f64`, so one division is correctly rounded. Anything else needs a
/// correctly rounded parser.
#[inline(always)]
pub(super) fn exact_decimal(mantissa: u64, fraction: usize) -> Option<f64> {
    if mantissa >= EXACT_MANTISSA {
        return None;
    }
    Some(mantissa as f64 / POW10.get(fraction)?)
}
