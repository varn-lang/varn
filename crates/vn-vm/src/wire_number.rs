#[inline(always)]
pub(crate) fn write_int(n: i64, out: &mut String) {
    out.push_str(itoa::Buffer::new().format(n));
}

pub(crate) fn write_finite_float(f: f64, out: &mut String) {
    if !write_short_decimal(f, out) {
        out.push_str(ryu::Buffer::new().format_finite(f));
    }
}

fn write_short_decimal(f: f64, out: &mut String) -> bool {
    const POWERS: [f64; 5] = [1.0, 10.0, 100.0, 1000.0, 10000.0];
    let magnitude = f.abs();
    if !(1e-4..1e9).contains(&magnitude) {
        return false;
    }
    for (decimals, power) in POWERS.iter().enumerate() {
        let scaled = (magnitude * power).round();
        if scaled / power != magnitude {
            continue;
        }
        let scaled = scaled as i64;
        let divisor = POWERS[decimals] as i64;
        if f < 0.0 {
            out.push('-');
        }
        write_int(scaled / divisor, out);
        out.push('.');
        if decimals == 0 {
            out.push('0');
            return true;
        }
        let fraction = scaled % divisor;
        let mut digits = decimals;
        let mut shifted = fraction;
        while shifted > 0 {
            digits -= 1;
            shifted /= 10;
        }
        for _ in 0..digits {
            out.push('0');
        }
        write_int(fraction, out);
        return true;
    }
    false
}
