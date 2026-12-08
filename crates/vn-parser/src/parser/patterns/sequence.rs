use super::{parse_pattern, Sequence};
use crate::error::{PResult, ParseError};
use crate::expressions::parse_expr;
use crate::stream::TokenStream;
use vn_core::ast::{ArrayPatternEl, Pattern};
use vn_core::TokenKind;

pub(super) fn parse_hash_pattern(s: &mut TokenStream) -> PResult<Pattern> {
    let hash_range = s.range();
    s.advance();
    if s.check(TokenKind::LBracket) {
        let pattern = parse_sequence_pattern(s, Sequence::Tuple)?;
        let full_range = s.span_from(hash_range);
        if let Pattern::Tuple { elements, rest, .. } = pattern {
            return Ok(Pattern::Tuple {
                elements,
                rest,
                range: full_range,
            });
        }
        return Ok(pattern);
    }
    if s.check(TokenKind::LBrace) {
        return Err(ParseError::invalid(
            vn_core::ForeignForm::HashRecord.message(),
        ));
    }
    Err(ParseError::invalid(
        "expected `#[...]` for a tuple pattern".to_owned(),
    ))
}

pub(super) fn parse_sequence_pattern(s: &mut TokenStream, kind: Sequence) -> PResult<Pattern> {
    let range = s.range();
    s.advance();
    let mut elements: Vec<Option<ArrayPatternEl>> = vec![];
    let mut rest = None;

    while !s.check(kind.closing()) && !s.is_eof() {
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
    s.expect(kind.closing())?;
    let full_range = s.span_from(range);
    Ok(match kind {
        Sequence::Array => Pattern::Array {
            elements,
            rest,
            range: full_range,
        },
        Sequence::Tuple => Pattern::Tuple {
            elements,
            rest,
            range: full_range,
        },
    })
}
