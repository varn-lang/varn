pub(super) fn is_single_char(content: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(content) else {
        return false;
    };
    let mut chars = text.chars();
    match chars.next() {
        Some('\\') => {
            let escape = chars.as_str();
            escape.chars().count() == 1
                || (escape.starts_with("u{")
                    && escape.ends_with('}')
                    && escape.matches('}').count() == 1)
        }
        Some(_) => chars.next().is_none(),
        None => false,
    }
}

pub(super) fn is_suffix_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}
pub(super) fn number_problem(text: &[u8], following: Option<u8>) -> Option<&'static str> {
    if following.is_some_and(is_suffix_byte) {
        return Some("a number can only end with `n` (bigint) or `d` (decimal), not with other letters or digits");
    }
    let (digits, prefixed) = match text {
        [b'0', b'x' | b'X' | b'b' | b'B' | b'o' | b'O', rest @ ..] => (rest, true),
        _ => (text, false),
    };
    let digits = match digits {
        [body @ .., b'n' | b'd'] => body,
        _ => digits,
    };
    if prefixed && digits.iter().all(|byte| *byte == b'_') {
        return Some("a prefixed number needs at least one digit after the prefix");
    }
    if digits.windows(2).any(|pair| pair == b"__")
        || digits.first() == Some(&b'_')
        || digits.last() == Some(&b'_')
    {
        return Some("the digit separator `_` must sit between two digits");
    }
    if !prefixed
        && digits.windows(2).any(|pair| {
            (pair[0] == b'_' && !pair[1].is_ascii_digit())
                || (pair[1] == b'_' && !pair[0].is_ascii_digit())
        })
    {
        return Some("the digit separator `_` must sit between two digits");
    }
    if !prefixed && matches!(digits.last(), Some(b'e' | b'E' | b'+' | b'-')) {
        return Some("an exponent needs digits after `e`");
    }
    None
}
