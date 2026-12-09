pub fn is_identifier_start_char(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}

pub fn is_identifier_part_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

pub fn is_member_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(is_identifier_start_char) && chars.all(is_identifier_part_char)
}
