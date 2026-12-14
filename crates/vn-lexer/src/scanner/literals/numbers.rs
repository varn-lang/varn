use super::helpers::{is_suffix_byte, number_problem};
use crate::char_class::{is_binary_digit, is_digit, is_hex_digit, is_octal_digit};
use crate::token_kind::{
    BIGINT_LITERAL, BINARY_LITERAL, DECIMAL_LITERAL, FLOAT_LITERAL, HEX_LITERAL, INTEGER_LITERAL,
    OCTAL_LITERAL,
};
use crate::token_record::{push_token, TokenRecord};

impl super::super::Scanner<'_> {
    pub(crate) fn scan_number(&mut self, tokens: &mut Vec<TokenRecord>, lexemes: &mut Vec<u8>) {
        let start = self.pos;
        self.scan_number_token(tokens, lexemes);
        let following = self.src.get(self.pos).copied();
        if let Some(problem) = number_problem(&self.src[start..self.pos], following) {
            let end = if following.is_some_and(is_suffix_byte) {
                let mut end = self.pos;
                while self.src.get(end).copied().is_some_and(is_suffix_byte) {
                    end += 1;
                }
                end
            } else {
                self.pos
            };
            self.report_span(
                vn_core::ErrorCode::InvalidNumericLiteral,
                problem,
                start,
                end,
            );
            // The stray letters and digits belong to the malformed literal that was
            // just reported: leaving them behind would lex as a second token and
            // add a spurious parse error after the real one.
            self.cur_col += (end - self.pos) as u32;
            self.pos = end;
        }
    }

    fn scan_number_token(&mut self, tokens: &mut Vec<TokenRecord>, lexemes: &mut Vec<u8>) {
        let start = self.pos;
        let (sl, sc) = self.location();

        if self.peek(0) == b'0' && (self.peek(1) == b'b' || self.peek(1) == b'B') {
            self.cur_col += 2;
            self.pos += 2;
            while is_binary_digit(self.peek(0)) || self.peek(0) == b'_' {
                self.cur_col += 1;
                self.pos += 1;
            }
            let bigint = self.peek(0) == b'n';
            if bigint {
                self.cur_col += 1;
                self.pos += 1;
            }
            let (el, ec) = self.location();
            push_token(
                tokens,
                lexemes,
                self.src,
                if bigint {
                    BIGINT_LITERAL
                } else {
                    BINARY_LITERAL
                },
                sl,
                sc,
                start as u32,
                el,
                ec,
                self.pos as u32,
                start,
                self.pos,
            );
            return;
        }

        if self.peek(0) == b'0' && (self.peek(1) == b'o' || self.peek(1) == b'O') {
            self.cur_col += 2;
            self.pos += 2;
            while is_octal_digit(self.peek(0)) || self.peek(0) == b'_' {
                self.cur_col += 1;
                self.pos += 1;
            }
            let bigint = self.peek(0) == b'n';
            if bigint {
                self.cur_col += 1;
                self.pos += 1;
            }
            let (el, ec) = self.location();
            push_token(
                tokens,
                lexemes,
                self.src,
                if bigint {
                    BIGINT_LITERAL
                } else {
                    OCTAL_LITERAL
                },
                sl,
                sc,
                start as u32,
                el,
                ec,
                self.pos as u32,
                start,
                self.pos,
            );
            return;
        }

        if self.peek(0) == b'0' && (self.peek(1) == b'x' || self.peek(1) == b'X') {
            self.cur_col += 2;
            self.pos += 2;
            while is_hex_digit(self.peek(0)) || self.peek(0) == b'_' {
                self.cur_col += 1;
                self.pos += 1;
            }
            let bigint = self.peek(0) == b'n';
            if bigint {
                self.cur_col += 1;
                self.pos += 1;
            }
            let (el, ec) = self.location();
            push_token(
                tokens,
                lexemes,
                self.src,
                if bigint { BIGINT_LITERAL } else { HEX_LITERAL },
                sl,
                sc,
                start as u32,
                el,
                ec,
                self.pos as u32,
                start,
                self.pos,
            );
            return;
        }

        while is_digit(self.peek(0)) || self.peek(0) == b'_' {
            self.cur_col += 1;
            self.pos += 1;
        }
        let mut is_float = false;

        if self.peek(0) == b'.' && is_digit(self.peek(1)) {
            is_float = true;
            self.cur_col += 1;
            self.pos += 1;
            while is_digit(self.peek(0)) || self.peek(0) == b'_' {
                self.cur_col += 1;
                self.pos += 1;
            }
        }

        if self.peek(0) == b'e' || self.peek(0) == b'E' {
            is_float = true;
            self.cur_col += 1;
            self.pos += 1;
            if self.peek(0) == b'+' || self.peek(0) == b'-' {
                self.cur_col += 1;
                self.pos += 1;
            }
            while is_digit(self.peek(0)) {
                self.cur_col += 1;
                self.pos += 1;
            }
        }
        let bigint = self.peek(0) == b'n';
        let decimal_suffix = !bigint && self.peek(0) == b'd';
        if bigint || decimal_suffix {
            self.cur_col += 1;
            self.pos += 1;
        }
        let (el, ec) = self.location();
        let kind = if bigint {
            BIGINT_LITERAL
        } else if decimal_suffix {
            DECIMAL_LITERAL
        } else if is_float {
            FLOAT_LITERAL
        } else {
            INTEGER_LITERAL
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
            start,
            self.pos,
        );
    }
}
