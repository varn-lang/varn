use super::helpers::is_single_char;
use crate::token_kind::{CHAR_TOK, STR};
use crate::token_record::{push_token, TokenRecord};

impl super::super::Scanner<'_> {
    pub(crate) fn scan_string(
        &mut self,
        quote: u8,
        tokens: &mut Vec<TokenRecord>,
        lexemes: &mut Vec<u8>,
    ) {
        let start = self.pos;
        let (sl, sc) = self.location();

        if quote == b'"' && self.peek(1) == b'"' && self.peek(2) == b'"' {
            self.cur_col += 3;
            self.pos += 3;
            let mut content_start = self.pos;
            if !self.is_eof() && self.peek(0) == b'\r' && self.peek(1) == b'\n' {
                self.cur_line += 1;
                self.cur_col = 0;
                self.pos += 2;
                content_start = self.pos;
            } else if !self.is_eof() && self.peek(0) == b'\n' {
                self.cur_line += 1;
                self.cur_col = 0;
                self.pos += 1;
                content_start = self.pos;
            }

            while !self.is_eof() {
                if self.peek(0) == b'"' && self.peek(1) == b'"' && self.peek(2) == b'"' {
                    break;
                }
                if self.peek(0) == b'\n' {
                    self.cur_line += 1;
                    self.cur_col = 0;
                    self.pos += 1;
                } else if self.peek(0) == b'\r' && self.peek(1) == b'\n' {
                    self.cur_line += 1;
                    self.cur_col = 0;
                    self.pos += 2;
                } else {
                    self.advance_byte();
                }
            }
            let content_end = self.pos;
            if self.is_eof() {
                self.report_unterminated(
                    vn_core::ErrorCode::UnterminatedString,
                    "unterminated string literal",
                    start,
                );
            } else {
                self.cur_col += 3;
                self.pos += 3;
            }
            let (el, ec) = self.location();
            push_token(
                tokens,
                lexemes,
                self.src,
                crate::token_kind::RAW_STR,
                sl,
                sc,
                start as u32,
                el,
                ec,
                self.pos as u32,
                content_start,
                content_end,
            );
            return;
        }

        self.cur_col += 1;
        self.pos += 1;
        let content_start = self.pos;

        while !self.is_eof() && self.peek(0) != quote {
            if self.peek(0) == b'\\' {
                self.cur_col += 1;
                self.pos += 1;
                if !self.is_eof() {
                    self.advance_byte();
                }
            } else {
                self.advance_byte();
            }
        }
        let content_end = self.pos;
        if self.is_eof() {
            self.report_unterminated(
                vn_core::ErrorCode::UnterminatedString,
                "unterminated string literal",
                start,
            );
        } else {
            self.cur_col += 1;
            self.pos += 1;
        }

        let (el, ec) = self.location();

        let kind = if quote == b'\'' && is_single_char(&self.src[content_start..content_end]) {
            CHAR_TOK
        } else {
            STR
        };

        push_token(
            tokens,
            lexemes,
            self.src,
            kind,
            sl,
            sc,
            start as u32,
            el,
            ec,
            self.pos as u32,
            content_start,
            content_end,
        );
    }
}
