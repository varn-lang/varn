#[inline]
pub fn char_len(s: &str, ascii: bool) -> usize {
    if ascii {
        s.len()
    } else {
        s.chars().count()
    }
}

#[inline]
pub fn char_range_to_bytes(s: &str, ascii: bool, si: usize, ei: usize) -> (usize, usize) {
    if ascii {
        return (si, ei);
    }
    let mut bs = s.len();
    let mut be = s.len();
    for (chars_seen, (byte_idx, _)) in s.char_indices().enumerate() {
        if chars_seen == si {
            bs = byte_idx;
        }
        if chars_seen == ei {
            be = byte_idx;
            break;
        }
    }
    (bs, be)
}

#[derive(Clone, Copy)]
pub struct CsvSyntax {
    pub delimiter: u8,
    pub has_header: bool,
    pub trim: bool,
}

pub fn csv_delimiter(delimiter: &str) -> Result<u8, crate::NativeError> {
    match delimiter.as_bytes() {
        [byte] if byte.is_ascii() && !matches!(byte, b'"' | b'\r' | b'\n') => Ok(*byte),
        _ => Err(crate::NativeError::range_error(format!(
            "CSV delimiter must be one ASCII character other than a quote or a line break, not {delimiter:?}"
        ))),
    }
}

#[inline]
pub fn find_bytes(haystack: &str, needle: &str) -> Option<usize> {
    const FALSE_STARTS: usize = 8;
    let (haystack, needle) = (haystack.as_bytes(), needle.as_bytes());
    let Some((&first, rest)) = needle.split_first() else {
        return Some(0);
    };
    let mut from = 0;
    for _ in 0..FALSE_STARTS {
        let at = from + memchr::memchr(first, haystack.get(from..)?)?;
        from = at + 1;
        if haystack[from..].starts_with(rest) {
            return Some(at);
        }
    }
    memchr::memmem::find(&haystack[from..], needle).map(|at| from + at)
}

#[inline]
pub fn rfind_bytes(haystack: &str, needle: &str) -> Option<usize> {
    memchr::memmem::rfind(haystack.as_bytes(), needle.as_bytes())
}

#[inline]
pub fn byte_to_char_idx(s: &str, ascii: bool, byte_idx: usize) -> i64 {
    if ascii {
        byte_idx as i64
    } else {
        s[..byte_idx].chars().count() as i64
    }
}

fn substring_bounds(len: usize, start: i64, end: Option<i64>) -> Result<(usize, usize), String> {
    let end = end.unwrap_or(len as i64);
    match (usize::try_from(start), usize::try_from(end)) {
        (Ok(s), Ok(e)) if s <= e && e <= len => Ok((s, e)),
        _ => Err(format!("substring: {start}..{end} is outside 0..{len}")),
    }
}

#[inline]
pub fn substring_bytes(
    text: &str,
    ascii: bool,
    start: i64,
    end: Option<i64>,
) -> Result<(usize, usize), String> {
    let (from, to) = substring_bounds(char_len(text, ascii), start, end)?;
    Ok(char_range_to_bytes(text, ascii, from, to))
}

#[inline]
pub fn slice_bytes(
    text: &str,
    ascii: bool,
    start: i64,
    end: Option<i64>,
) -> Result<(usize, usize), String> {
    let (from, to) = vn_core::slice_range(char_len(text, ascii), Some(start), end)?;
    Ok(char_range_to_bytes(text, ascii, from, to))
}

pub fn char_index_of(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    find_bytes(haystack, needle).map(|at| char_len(&haystack[..at], haystack[..at].is_ascii()))
}

pub fn char_last_index_of(haystack: &str, needle: &str) -> Option<usize> {
    let ascii = haystack.is_ascii();
    if needle.is_empty() {
        return Some(char_len(haystack, ascii));
    }
    rfind_bytes(haystack, needle).map(|b| byte_to_char_idx(haystack, ascii, b) as usize)
}

pub fn split_ranges(text: &str, separator: Option<&str>, out: &mut Vec<(usize, usize)>) {
    let base = text.as_ptr() as usize;
    match separator {
        Some(sep) if sep.len() == 1 => {
            let byte = sep.as_bytes()[0];
            out.reserve(text.as_bytes().iter().filter(|&&b| b == byte).count() + 1);
            for part in text.split(byte as char) {
                out.push((part.as_ptr() as usize - base, part.len()));
            }
        }
        Some(sep) if !sep.is_empty() => {
            for part in text.split(sep) {
                out.push((part.as_ptr() as usize - base, part.len()));
            }
        }
        Some(_) | None => {
            out.reserve(text.len());
            for (offset, c) in text.char_indices() {
                out.push((offset, c.len_utf8()));
            }
        }
    }
}

/// Byte ranges of the lines of `text`, split at every Unicode mandatory line
/// break (UAX #14): `\n`, `\r\n`, a lone `\r`, VT, FF, NEL, LS and PS. The
/// terminator is not part of a line, and a final terminator does not open an
/// empty line.
pub fn line_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let width = match c {
            '\r' if matches!(chars.peek(), Some((_, '\n'))) => {
                chars.next();
                2
            }
            '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}' => c.len_utf8(),
            _ => continue,
        };
        out.push((start, at - start));
        start = at + width;
    }
    if start < text.len() {
        out.push((start, text.len() - start));
    }
    out
}
