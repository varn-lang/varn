use super::parse_pattern;
use crate::error::{PResult, ParseError};
use crate::expressions::parse_expr;
use crate::stream::TokenStream;
use vn_core::ast::{ArrayPatternEl, Pattern};
use vn_core::TokenKind;

pub(super) fn parse_hash_pattern(s: &mut TokenStream) -> PResult<Pattern> {
    s.advance();
    Err(ParseError::invalid(if s.check(TokenKind::LBrace) {
        vn_core::ForeignForm::HashRecord.message()
    } else {
        vn_core::ForeignForm::HashTuple.message()
    }))
}

pub(super) fn parse_sequence_pattern(s: &mut TokenStream) -> PResult<Pattern> {
    let range = s.range();
    s.advance();
    let mut elements: Vec<Option<ArrayPatternEl>> = vec![];
    let mut rest = None;

    while !s.check(TokenKind::RBracket) && !s.is_eof() {
        if s.check(TokenKind::Comma) {
            return Err(ParseError::invalid(
                vn_core::ForeignForm::ArrayHole.message(),
            ));
        }
        if s.check(TokenKind::DotDotDot) {
            s.advance();
            rest = Some(Box::new(parse_pattern(s)?));
            s.eat(TokenKind::Comma);
            break;
        }
        let mut pat = parse_pattern(s)?;
        if s.eat(TokenKind::Eq) {
            let default = parse_expr(s)?;
            let assign_range = s.span_from(*pat.range());
            pat = Pattern::Assignment {
                left: Box::new(pat),
                right: default,
                range: assign_range,
            };
        }
        elements.push(Some(ArrayPatternEl { pattern: pat }));
        s.eat(TokenKind::Comma);
    }
    s.expect(TokenKind::RBracket)?;
    let full_range = s.span_from(range);
    Ok(Pattern::Array {
        elements,
        rest,
        range: full_range,
    })
}
