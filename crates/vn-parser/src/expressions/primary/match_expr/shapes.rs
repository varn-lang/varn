use crate::error::{PResult, ParseError};
use crate::stream::TokenStream;
use vn_core::ast::{MatchField, MatchPattern, SequenceRest};
use vn_core::TokenKind;

use super::patterns::parse_match_pattern;

pub(super) fn parse_match_list(
    s: &mut TokenStream,
    open: TokenKind,
    close: TokenKind,
) -> PResult<Vec<MatchPattern>> {
    s.expect(open)?;
    let mut items = Vec::new();
    while !s.check(close) && !s.is_eof() {
        items.push(parse_match_pattern(s)?);
        if !s.eat(TokenKind::Comma) {
            break;
        }
    }
    s.expect(close)?;
    Ok(items)
}

pub(super) fn parse_hash_match_pattern(s: &mut TokenStream) -> PResult<MatchPattern> {
    s.expect(TokenKind::Hash)?;
    if s.check(TokenKind::LBracket) {
        s.expect(TokenKind::LBracket)?;
        let mut items = vec![];
        while !s.check(TokenKind::RBracket) && !s.is_eof() {
            items.push(parse_match_pattern(s)?);
            if !s.eat(TokenKind::Comma) {
                break;
            }
        }
        s.expect(TokenKind::RBracket)?;
        return Ok(MatchPattern::Tuple(items));
    }
    if s.check(TokenKind::LBrace) {
        let (fields, rest) = parse_match_fields(s)?;
        return Ok(MatchPattern::Record { fields, rest });
    }
    Err(ParseError::invalid(
        "expected `#[...]` for a tuple pattern or `#{...}` for a record pattern".to_owned(),
    ))
}

pub(super) fn parse_array_match_pattern(s: &mut TokenStream) -> PResult<MatchPattern> {
    s.expect(TokenKind::LBracket)?;
    let mut elements = Vec::new();
    let mut rest = SequenceRest::Closed;
    while !s.check(TokenKind::RBracket) && !s.is_eof() {
        if s.eat(TokenKind::DotDotDot) {
            rest = if s.check(TokenKind::Identifier) {
                let range = s.range();
                SequenceRest::Bind {
                    name: s.consume_lexeme(),
                    range,
                }
            } else {
                s.eat(TokenKind::Placeholder);
                SequenceRest::Open
            };
            s.eat(TokenKind::Comma);
            if !s.check(TokenKind::RBracket) {
                return Err(ParseError::invalid(
                    "a rest pattern must be the last element of an array pattern",
                ));
            }
            break;
        }
        elements.push(parse_match_pattern(s)?);
        if !s.eat(TokenKind::Comma) {
            break;
        }
    }
    s.expect(TokenKind::RBracket)?;
    Ok(MatchPattern::Array { elements, rest })
}

pub(super) fn parse_match_fields(s: &mut TokenStream) -> PResult<(Vec<MatchField>, bool)> {
    s.expect(TokenKind::LBrace)?;
    let mut fields: Vec<MatchField> = Vec::new();
    let mut rest = false;
    while !s.check(TokenKind::RBrace) && !s.is_eof() {
        if s.eat(TokenKind::DotDotDot) {
            rest = true;
            s.eat(TokenKind::Comma);
            if !s.check(TokenKind::RBrace) {
                return Err(ParseError::invalid(
                    "`...` must be the last entry of a record pattern".to_owned(),
                ));
            }
            break;
        }
        let range = s.range();
        let name = s.expect_id()?;
        if fields.iter().any(|f| f.name == name) {
            return Err(ParseError::invalid(format!(
                "the pattern already names the field '{}'",
                s.interner.resolve(name)
            )));
        }
        let pattern = if s.eat(TokenKind::Colon) {
            Some(parse_match_pattern(s)?)
        } else {
            None
        };
        fields.push(MatchField {
            name,
            name_range: s.prev_range(),
            pattern,
            range,
        });
        if !s.eat(TokenKind::Comma) {
            break;
        }
    }
    s.expect(TokenKind::RBrace)?;
    Ok((fields, rest))
}
