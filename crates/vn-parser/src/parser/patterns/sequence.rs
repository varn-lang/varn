use super::{parse_pattern, Sequence};
use crate::error::{PResult, ParseError};
use crate::expressions::parse_expr;
use crate::stream::TokenStream;
use vn_core::ast::{ArrayPatternEl, ObjPatternProp, Pattern};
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
        s.advance();
        let mut properties = vec![];
        let mut rest = None;
        while !s.check(TokenKind::RBrace) && !s.is_eof() {
            if s.check(TokenKind::DotDotDot) {
                s.advance();
                rest = Some(Box::new(parse_pattern(s)?));
                s.eat(TokenKind::Comma);
                break;
            }
            let prop_range = s.range();
            let key = s.consume_name();
            let (value, shorthand) = if s.eat(TokenKind::Colon) {
                (parse_pattern(s)?, false)
            } else {
                (
                    Pattern::Identifier {
                        name: key,
                        range: prop_range,
                        origin: vn_core::ast::BindingOrigin::Written,
                    },
                    true,
                )
            };
            let value = if s.eat(TokenKind::Eq) {
                let default = parse_expr(s)?;
                let assign_range = s.span_from(prop_range);
                Pattern::Assignment {
                    left: Box::new(value),
                    right: default,
                    range: assign_range,
                }
            } else {
                value
            };
            let full_prop_range = s.span_from(prop_range);
            properties.push(ObjPatternProp {
                key,
                value,
                shorthand,
                range: full_prop_range,
            });
            s.eat(TokenKind::Comma);
        }
        s.expect(TokenKind::RBrace)?;
        let full_range = s.span_from(hash_range);
        return Ok(Pattern::Object {
            properties,
            rest,
            is_hash: true,
            range: full_range,
        });
    }
    Err(ParseError::invalid(
        "expected `#[...]` for a tuple pattern or `#{...}` for a record pattern".to_owned(),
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
