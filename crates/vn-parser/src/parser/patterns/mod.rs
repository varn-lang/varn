mod object_decorator;
mod sequence;

pub use object_decorator::parse_decorator_list;
use object_decorator::parse_object_pattern;
use sequence::{parse_hash_pattern, parse_sequence_pattern};

use crate::error::{PResult, ParseError};
use crate::stream::TokenStream;
use vn_core::ast::Pattern;
use vn_core::TokenKind;

pub fn parse_pattern(s: &mut TokenStream) -> PResult<Pattern> {
    let kind = s.kind();
    let range = s.range();
    if kind == TokenKind::Hash {
        return parse_hash_pattern(s);
    }
    if kind == TokenKind::LBracket {
        return parse_sequence_pattern(s);
    }
    if kind == TokenKind::LBrace {
        return parse_object_pattern(s);
    }
    if kind == TokenKind::LParen {
        return Err(ParseError::invalid(
            "a tuple pattern is written `[a, b]`: `(a, b)` only groups an expression".to_owned(),
        ));
    }
    if kind == TokenKind::DotDotDot {
        s.advance();
        let inner = parse_pattern(s)?;
        let full_range = s.span_from(range);
        return Ok(Pattern::Rest {
            argument: Box::new(inner),
            range: full_range,
        });
    }
    if kind == TokenKind::Placeholder {
        s.advance();
        let full_range = s.span_from(range);
        return Ok(Pattern::Identifier {
            name: s.interner.intern(TokenKind::Placeholder.as_str()),
            range: full_range,
            origin: vn_core::ast::BindingOrigin::Written,
        });
    }
    let name = s.expect_id()?;
    let full_range = s.span_from(range);
    Ok(Pattern::Identifier {
        name,
        range: full_range,
        origin: vn_core::ast::BindingOrigin::Written,
    })
}
