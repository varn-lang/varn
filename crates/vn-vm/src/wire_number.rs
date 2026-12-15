#[inline(always)]
pub(crate) fn write_int(n: i64, out: &mut String) {
    out.push_str(itoa::Buffer::new().format(n));
}

pub(crate) fn write_finite_float(f: f64, out: &mut String) {
    match vn_core::ShortDecimal::of(f) {
        Some(short) => out.push_str(short.as_str()),
        None => out.push_str(ryu::Buffer::new().format_finite(f)),
    }
}

pub(crate) fn write_finite_f32(f: f32, out: &mut String) {
    out.push_str(ryu::Buffer::new().format_finite(f));
}
