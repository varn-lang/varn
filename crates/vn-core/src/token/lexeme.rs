use super::kind::TokenKind;
use crate::source::SourceRange;

#[derive(Clone, Copy, Debug)]
pub enum ParsedNumber {
    Int(i64),
    Float(f64),
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub range: SourceRange,

    pub parsed_num: Option<ParsedNumber>,

    pub lex_start: u32,
    pub lex_len: u32,
}

impl Token {
    pub fn new(kind: TokenKind, range: SourceRange, lex_start: u32, lex_len: u32) -> Self {
        Token {
            kind,
            range,
            parsed_num: None,
            lex_start,
            lex_len,
        }
    }

    pub fn is(&self, kind: TokenKind) -> bool {
        self.kind == kind
    }

    #[inline]
    pub fn get_lexeme<'a>(&self, buf: &'a [u8]) -> &'a str {
        let start = self.lex_start as usize;
        let end = (self.lex_start + self.lex_len) as usize;
        std::str::from_utf8(&buf[start..end]).unwrap_or("")
    }
}
