use super::super::*;
use super::FastJsonParser;
use vn_core::text_repr::first_unquotable;

impl<'a, 'ctx> FastJsonParser<'a, 'ctx> {
    pub(in super::super) fn read_string_text(&mut self) -> Option<std::borrow::Cow<'a, str>> {
        let bytes: &'a [u8] = self.bytes;
        let text: &'a str = self.text;
        let special = |from: usize| Some(from + first_unquotable(bytes.get(from..)?)?);
        let mut chunk = self.pos + 1;
        let mut at = special(chunk)?;
        if bytes[at] == b'"' {
            self.pos = at + 1;
            return Some(std::borrow::Cow::Borrowed(text.get(chunk..at)?));
        }
        let mut out = std::mem::take(&mut self.unescaped);
        out.clear();
        loop {
            out.push_str(text.get(chunk..at)?);
            match bytes[at] {
                b'"' => {
                    self.pos = at + 1;
                    return Some(std::borrow::Cow::Owned(out));
                }
                b'\\' => {}
                _ => return None,
            }
            chunk = at + 2;
            match *bytes.get(at + 1)? {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'b' => out.push('\x08'),
                b'f' => out.push('\x0c'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    let (unit, end) = Self::unicode_escape(bytes, at)?;
                    out.push(unit);
                    chunk = end;
                }
                _ => return None,
            }
            at = special(chunk)?;
        }
    }

    fn unicode_escape(bytes: &[u8], at: usize) -> Option<(char, usize)> {
        let high = Self::hex4(bytes, at + 2)?;
        let end = at + 6;
        if !(0xD800..0xDC00).contains(&high) {
            return Some((std::char::from_u32(high)?, end));
        }
        if bytes.get(end..end + 2) != Some(b"\\u") {
            return None;
        }
        let low = Self::hex4(bytes, end + 2)?;
        if !(0xDC00..0xE000).contains(&low) {
            return None;
        }
        let code = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
        Some((std::char::from_u32(code)?, end + 6))
    }

    pub(super) fn hex4(bytes: &[u8], at: usize) -> Option<u32> {
        let digits = bytes.get(at..at + 4)?;
        std::str::from_utf8(digits)
            .ok()
            .filter(|text| text.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|text| u32::from_str_radix(text, 16).ok())
    }

    #[inline]
    pub(in super::super) fn parse_string(&mut self) -> Option<VmValue> {
        let text = self.read_string_text()?;
        let value = self.ctx.heap.alloc_str_dynamic(&text);
        if let std::borrow::Cow::Owned(used) = text {
            self.unescaped = used;
        }
        Some(value)
    }
}
