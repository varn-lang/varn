use vn_macros::natives;
use vn_types::NativeError;


natives! {
    class float {
        MAX_VALUE => f64::MAX,
        LOWEST => f64::MIN,
        MIN_POSITIVE => f64::MIN_POSITIVE,
        NAN => f64::NAN,
        INFINITY => f64::INFINITY,
        NEG_INFINITY => f64::NEG_INFINITY,
        EPSILON => f64::EPSILON,
        parse(s) => {
            s.trim()
                .parse::<f64>()
                .map_err(|e| NativeError::std(vn_core::StdErrorClass::Parse, format!("float.parse({s:?}): {e}")))
        },
        tryParse(s) => s.trim().parse::<f64>().ok(),
        fromBits(bits) => f64::from_bits(bits as u64),
        fromBits32(bits) => f64::from(f32::from_bits(bits as u32)),
        toBits(this) => this.to_bits() as i64,
        isNaN(this) => this.is_nan(),
        isFinite(this) => this.is_finite(),
        isInfinite(this) => this.is_infinite(),
        toString(this) => vn_core::float_to_string(this),
        valueOf(this) => this,
        toFixed(this, digits) => {
            let d = vn_core::fixed_digits(digits).ok_or_else(|| {
                NativeError::range_error(format!("toFixed: digits must be within 0..={}", vn_core::FIXED_MAX_DIGITS))
            })?;
            Ok(vn_core::float_to_fixed(this, d))
        },
        abs(this) => this.abs(),
        sign(this) => vn_core::fsign(this),
        negate(this) => -this,
        min(this, other) => vn_core::fmin(this, other),
        max(this, other) => vn_core::fmax(this, other),
        clamp(this, lo, hi) => {
            if lo > hi {
                return Err(NativeError::range_error(format!("clamp: the lower bound {lo} is above the upper bound {hi}")));
            }
            Ok(vn_core::fmin(vn_core::fmax(this, lo), hi))
        },
        pow(this, exponent) => vn_core::pow_float(this, exponent),
        isInteger(this) => this.is_finite() && this.fract() == 0.0,
        floor(this) => this.floor(),
        ceil(this) => this.ceil(),
        round(this) => this.round(),
        trunc(this) => this.trunc(),
        toFloat(this) => this,
        toInt(this) => {
            vn_core::float_trunc_to_int(this).map_err(|fault| {
                let message = fault.describe(this, "int");
                if fault.is_overflow() { NativeError::integer_overflow(message) } else { NativeError::range_error(message) }
            })
        },
    }
}
