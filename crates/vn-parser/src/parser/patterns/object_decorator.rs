use super::parse_pattern;
use crate::error::{PResult, ParseError};
use crate::expressions::{parse_call_args_pub, parse_expr};
use crate::stream::TokenStream;
use vn_core::ast::{Decorator, ExprId, ExprKind, ObjPatternProp, Pattern};
use vn_core::TokenKind;

pub(super) fn parse_object_pattern(s: &mut TokenStream) -> PResult<Pattern> {
    let range = s.range();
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
        } else if s.eat(TokenKind::As) {
            let alias_range = s.range();
            let alias = s.consume_name();
            (
                Pattern::Identifier {
                    name: alias,
                    range: alias_range,
                    origin: vn_core::ast::BindingOrigin::Written,
                },
                false,
            )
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
    let full_range = s.span_from(range);
    Ok(Pattern::Object {
        properties,
        rest,
        is_hash: false,
        range: full_range,
    })
}

pub fn parse_decorator_list(s: &mut TokenStream) -> PResult<Vec<Decorator>> {
    let mut decorators = vec![];
    while s.check(TokenKind::At) {
        let range = s.range();
        s.advance();
        let expr = parse_decorator_expr(s)?;
        let full_range = s.span_from(range);
        decorators.push(Decorator {
            expression: expr,
            range: full_range,
        });
    }
    Ok(decorators)
}

fn parse_decorator_expr(s: &mut TokenStream) -> PResult<ExprId> {
    let range = s.range();
    let name = s.expect_id()?;
    let mut expr = s.expr(range, ExprKind::Identifier { name });

    while s.eat(TokenKind::Dot) {
        let prop_range = s.range();
        let prop = s.expect_id()?;
        let start_range = s.expr_range(expr);
        let prop_expr = s.expr(prop_range, ExprKind::Identifier { name: prop });
        expr = s.expr(
            start_range.to(prop_range),
            ExprKind::Member {
                object: expr,
                property: prop_expr,
                computed: false,
                optional: false,
            },
        );
    }

    if s.check(TokenKind::LAngle) {
        return Err(ParseError::invalid(
            "decorators do not support generic type arguments".to_owned(),
        ));
    }
    if s.check(TokenKind::LParen) {
        let (type_args, args, call_range) = parse_call_args_pub(s)?;
        let start_range = s.expr_range(expr);
        expr = s.expr(
            start_range.to(call_range),
            ExprKind::Call {
                callee: expr,
                type_args,
                args,
                optional: false,
            },
        );
    }

    Ok(expr)
}
