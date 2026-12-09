use crate::char_class::is_identifier_part;
use crate::keywords::keyword_kind;
use crate::token_record::{push_token, TokenRecord};

impl super::super::Scanner<'_> {
    pub(crate) fn scan_identifier(&mut self, tokens: &mut Vec<TokenRecord>, lexemes: &mut Vec<u8>) {
        let start = self.pos;
        let (sl, sc) = self.location();

        if self.src[self.pos].is_ascii() {
            self.cur_col += 1;
            self.pos += 1;
        } else if let Ok(s) = std::str::from_utf8(&self.src[self.pos..]) {
            if let Some(ch) = s.chars().next() {
                let len = ch.len_utf8();
                self.cur_col += len as u32;
                self.pos += len;
            } else {
                self.cur_col += 1;
                self.pos += 1;
            }
        } else {
            self.cur_col += 1;
            self.pos += 1;
        }

        while !self.is_eof() {
            let c = self.peek(0);
            if c.is_ascii() {
                if is_identifier_part(c) {
                    self.cur_col += 1;
                    self.pos += 1;
                } else {
                    break;
                }
            } else if let Ok(s) = std::str::from_utf8(&self.src[self.pos..]) {
                if let Some(ch) = s.chars().next() {
                    if vn_core::identifier::is_identifier_part_char(ch) {
                        let len = ch.len_utf8();
                        self.cur_col += len as u32;
                        self.pos += len;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        let raw = &self.src[start..self.pos];
        let kind = keyword_kind(raw);
        let (el, ec) = self.location();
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
