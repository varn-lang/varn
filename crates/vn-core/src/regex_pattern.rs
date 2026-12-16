use std::fmt;

const CASE_INSENSITIVE: char = 'i';
const MULTI_LINE: char = 'm';
const DOT_MATCHES_NEWLINE: char = 's';
const IGNORE_WHITESPACE: char = 'x';

pub const FLAGS: [char; 4] = [
    CASE_INSENSITIVE,
    MULTI_LINE,
    DOT_MATCHES_NEWLINE,
    IGNORE_WHITESPACE,
];

pub const MODULE: &str = "core:types/regex";
pub const CLASS: &str = "Regex";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatternError {
    UnknownFlag(char),
    RepeatedFlag(char),
    Invalid(String),
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFlag(flag) => write!(
                f,
                "unknown regex flag '{flag}': the flags are i, m, s and x; matching is always global"
            ),
            Self::RepeatedFlag(flag) => write!(f, "repeated regex flag '{flag}': each flag is written once"),
            Self::Invalid(why) => write!(f, "Invalid regex pattern: {why}"),
        }
    }
}

pub fn compile(pattern: &str, flags: &str) -> Result<regex::Regex, PatternError> {
    if let Some(bad) = flags.chars().find(|c| !FLAGS.contains(c)) {
        return Err(PatternError::UnknownFlag(bad));
    }
    if let Some(repeated) = flags
        .char_indices()
        .find(|(at, c)| flags[..*at].contains(*c))
        .map(|(_, c)| c)
    {
        return Err(PatternError::RepeatedFlag(repeated));
    }
    regex::RegexBuilder::new(&ascii_digits(pattern))
        .case_insensitive(flags.contains(CASE_INSENSITIVE))
        .multi_line(flags.contains(MULTI_LINE))
        .dot_matches_new_line(flags.contains(DOT_MATCHES_NEWLINE))
        .ignore_whitespace(flags.contains(IGNORE_WHITESPACE))
        .build()
        .map_err(|e| PatternError::Invalid(e.to_string()))
}

/// `\d` and `\D` mean the ASCII digits, so a match of `\d+` is always text that
/// `int.parse` reads; the Unicode decimal digits are `\p{Nd}`. Every other
/// class, `\w`, `\s` and `` included, keeps its Unicode meaning.
fn ascii_digits(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('d') => out.push_str("[0-9]"),
            Some('D') => out.push_str("[^0-9]"),
            Some(escaped) => {
                out.push('\\');
                out.push(escaped);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Escapes every character that has a meaning in a pattern.
pub fn escape(text: &str) -> String {
    regex::escape(text)
}

/// Expands `template` for one match: `$$` is a dollar sign, `$n` and `${n}` are
/// numbered groups (every digit belongs to the number, so `$1x` is group 1
/// then `x`), `${name}` is a named group, and a `$` that starts none of these
/// stays a dollar sign. A group the pattern does not have is an error rather
/// than empty text.
fn expand(
    re: &regex::Regex,
    template: &str,
    caps: &regex::Captures<'_>,
    out: &mut String,
) -> Result<(), String> {
    let mut rest = template;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if rest.starts_with('$') {
            out.push('$');
            rest = &rest[1..];
        } else if digits > 0 {
            push_group(re, caps, &rest[..digits], out)?;
            rest = &rest[digits..];
        } else if let Some(braced) = rest.strip_prefix('{')
            && let Some(end) = braced.find('}')
        {
            push_group(re, caps, &braced[..end], out)?;
            rest = &braced[end + 1..];
        } else {
            out.push('$');
        }
    }
    out.push_str(rest);
    Ok(())
}

fn push_group(
    re: &regex::Regex,
    caps: &regex::Captures<'_>,
    reference: &str,
    out: &mut String,
) -> Result<(), String> {
    let found = match reference.parse::<usize>() {
        Ok(number) if number < caps.len() => caps.get(number),
        Ok(number) => {
            return Err(format!(
                "the replacement refers to group {number}, but the pattern has {} group(s)",
                caps.len() - 1
            ));
        }
        Err(_) if re.capture_names().flatten().any(|name| name == reference) => {
            caps.name(reference)
        }
        Err(_) => {
            return Err(format!(
                "the replacement refers to group '{reference}', which the pattern does not have"
            ));
        }
    };
    if let Some(group) = found {
        out.push_str(group.as_str());
    }
    Ok(())
}

/// Replaces the first match (or every match when `all`) of `re` in `text`.
pub fn replace(re: &regex::Regex, text: &str, template: &str, all: bool) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for caps in re.captures_iter(text) {
        let whole = caps
            .get(0)
            .expect("a capture set always holds the whole match");
        out.push_str(&text[last..whole.start()]);
        expand(re, template, &caps, &mut out)?;
        last = whole.end();
        if !all {
            break;
        }
    }
    out.push_str(&text[last..]);
    Ok(out)
}

/// Byte ranges of the pieces `text` splits into at each match of `re`. An empty
/// match at the very start or end of the text splits nothing, so `"abc"` split at
/// `x*` is `a`, `b`, `c`, the same as splitting at the empty string.
pub fn split_ranges(re: &regex::Regex, text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut last = 0;
    for found in re.find_iter(text) {
        if found.is_empty() && (found.start() == 0 || found.start() == text.len()) {
            continue;
        }
        out.push((last, found.start() - last));
        last = found.end();
    }
    out.push((last, text.len() - last));
    out
}
