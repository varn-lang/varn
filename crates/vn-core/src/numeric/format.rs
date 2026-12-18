use super::*;

pub fn write_float<W: std::fmt::Write + ?Sized>(out: &mut W, f: f64) -> std::fmt::Result {
    if let Some(short) = ShortDecimal::of(f) {
        return out.write_str(short.as_str());
    }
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
    write_shortest_finite(out, magnitude, buffer.format_finite(magnitude))
}

pub fn write_f32<W: std::fmt::Write + ?Sized>(out: &mut W, f: f32) -> std::fmt::Result {
    if f.is_nan() || f.is_infinite() || f == 0.0 {
        return write_float(out, f64::from(f));
    }
    if f.is_sign_negative() {
        out.write_char('-')?;
    }
    let magnitude = f.abs();
    let mut buffer = ryu::Buffer::new();
    write_shortest_finite(out, f64::from(magnitude), buffer.format_finite(magnitude))
}

pub fn f32_to_string(f: f32) -> String {
    let mut text = String::with_capacity(16);
    let _ = write_f32(&mut text, f);
    text
}

pub(super) fn write_shortest_finite<W: std::fmt::Write + ?Sized>(
    out: &mut W,
    magnitude: f64,
    shortest: &str,
) -> std::fmt::Result {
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
