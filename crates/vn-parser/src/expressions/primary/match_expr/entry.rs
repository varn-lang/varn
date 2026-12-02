use super::patterns::parse_match_pattern;
use crate::error::{PResult, ParseError};
use crate::stream::TokenStream;
use vn_core::ast::expr::MatchCase;
use vn_core::ast::{ExprId, MatchBody};
use vn_core::TokenKind;

pub(crate) fn parse_match_expr(s: &mut TokenStream) -> PResult<ExprId> {
    let range = s.range();
    s.advance();

    if !s.check(TokenKind::LParen) {
        return Err(ParseError::invalid(
            vn_core::ForeignForm::MatchWithoutParens.message(),
        ));
    }
    let open = s.range();
    s.advance();
    let subject = parse_match_subject_tuple(s, open)?;

    s.expect(TokenKind::LBrace)?;
    let mut cases = vec![];
    while !s.check(TokenKind::RBrace) && !s.is_eof() {
        cases.extend(parse_match_case(s)?);
    }
    s.expect(TokenKind::RBrace)?;
    let full_range = s.span_from(range);
    Ok(s.expr(full_range, vn_core::ast::ExprKind::Match { subject, cases }))
}

fn parse_match_subject_tuple(s: &mut TokenStream, open: vn_core::SourceRange) -> PResult<ExprId> {
    let first = super::super::super::parse_expr(s)?;
    if s.check(TokenKind::Comma) {
        return Err(ParseError::invalid(
            "a tuple subject is written `#[a, b]`: `match (a, b)` only takes one subject"
                .to_owned(),
        ));
    }
    s.expect(TokenKind::RParen)?;
    let _ = open;
    Ok(first)
}

fn parse_match_case(s: &mut TokenStream) -> PResult<Vec<MatchCase>> {
    let range = s.range();

    let mut patterns = vec![parse_match_pattern(s)?];
    while s.eat(TokenKind::Pipe) {
        patterns.push(parse_match_pattern(s)?);
    }

    let guard = if s.eat(TokenKind::If) {
        Some(super::super::super::parse_conditional_expr(s)?)
    } else {
        None
    };
    s.expect(TokenKind::FatArrow)?;
    let body = if s.check(TokenKind::LBrace) {
        MatchBody::Block(crate::parser::parse_block(s)?)
    } else {
        MatchBody::Expr(super::super::super::parse_expr(s)?)
    };
    s.eat(TokenKind::Comma);

    let full_case_range = s.span_from(range);
    let cases = patterns
        .into_iter()
        .map(|pattern| MatchCase {
            pattern,
            guard,
            body: body.clone(),
            range: full_case_range,
        })
        .collect();
    Ok(cases)
}
