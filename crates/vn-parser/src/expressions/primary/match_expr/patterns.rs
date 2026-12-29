use crate::error::{PResult, ParseError};
use crate::stream::TokenStream;
use vn_core::ast::{MatchPattern, VariantPayload};
use vn_core::TokenKind;

use super::shapes::{
    parse_array_match_pattern, parse_hash_match_pattern, parse_match_fields, parse_match_list,
};

pub(super) fn parse_match_pattern(s: &mut TokenStream) -> PResult<MatchPattern> {
    match s.kind() {
        TokenKind::Placeholder => {
            s.advance();
            Ok(MatchPattern::Wildcard)
        }
        TokenKind::Identifier => parse_identifier_match_pattern(s),
        TokenKind::Minus
            if matches!(
                s.peek_kind(1),
                TokenKind::IntegerLiteral
                    | TokenKind::FloatLiteral
                    | TokenKind::BinaryLiteral
                    | TokenKind::OctalLiteral
                    | TokenKind::HexLiteral
                    | TokenKind::BigIntLiteral
                    | TokenKind::DecimalLiteral
            ) =>
        {
            let expr = super::super::super::parse_unary_expr(s)?;
            Ok(MatchPattern::Literal(expr))
        }
        TokenKind::LParen => Err(ParseError::invalid(
            "a tuple pattern is written `[...]`: `(...)` in pattern position groups".to_owned(),
        )),
        TokenKind::LBracket => parse_array_match_pattern(s),
        TokenKind::LBrace => {
            let (fields, rest) = parse_match_fields(s)?;
            Ok(MatchPattern::Record { fields, rest })
        }
        TokenKind::Hash => parse_hash_match_pattern(s),
        TokenKind::EOF
        | TokenKind::Dynamic
        | TokenKind::IntegerLiteral
        | TokenKind::FloatLiteral
        | TokenKind::BinaryLiteral
        | TokenKind::OctalLiteral
        | TokenKind::HexLiteral
        | TokenKind::BigIntLiteral
        | TokenKind::Str
        | TokenKind::Char
        | TokenKind::Template
        | TokenKind::TemplateHead
        | TokenKind::TemplateMiddle
        | TokenKind::TemplateTail
        | TokenKind::RegularExpression
        | TokenKind::RParen
        | TokenKind::RBrace
        | TokenKind::RBracket
        | TokenKind::LAngle
        | TokenKind::RAngle
        | TokenKind::Semicolon
        | TokenKind::Comma
        | TokenKind::Dot
        | TokenKind::DotDot
        | TokenKind::DotDotDot
        | TokenKind::DotDotEq
        | TokenKind::Colon
        | TokenKind::ColonColon
        | TokenKind::Question
        | TokenKind::QuestionDot
        | TokenKind::QuestionLBracket
        | TokenKind::QuestionQuestion
        | TokenKind::QuestionQuestionEq
        | TokenKind::Plus
        | TokenKind::PlusPlus
        | TokenKind::PlusEq
        | TokenKind::Minus
        | TokenKind::MinusMinus
        | TokenKind::MinusEq
        | TokenKind::Star
        | TokenKind::StarStar
        | TokenKind::StarEq
        | TokenKind::StarStarEq
        | TokenKind::Slash
        | TokenKind::SlashEq
        | TokenKind::Percent
        | TokenKind::PercentEq
        | TokenKind::Amp
        | TokenKind::AmpAmp
        | TokenKind::AmpEq
        | TokenKind::AmpAmpEq
        | TokenKind::Pipe
        | TokenKind::PipePipe
        | TokenKind::PipeEq
        | TokenKind::PipePipeEq
        | TokenKind::PipeGt
        | TokenKind::Caret
        | TokenKind::CaretEq
        | TokenKind::Tilde
        | TokenKind::LtLt
        | TokenKind::LtLtEq
        | TokenKind::GtGt
        | TokenKind::GtGtEq
        | TokenKind::GtGtGt
        | TokenKind::GtGtGtEq
        | TokenKind::Eq
        | TokenKind::EqEq
        | TokenKind::EqEqEq
        | TokenKind::Bang
        | TokenKind::BangEq
        | TokenKind::BangEqEq
        | TokenKind::LtEq
        | TokenKind::GtEq
        | TokenKind::Arrow
        | TokenKind::FatArrow
        | TokenKind::Let
        | TokenKind::Const
        | TokenKind::Var
        | TokenKind::Function
        | TokenKind::Class
        | TokenKind::Struct
        | TokenKind::Interface
        | TokenKind::Type
        | TokenKind::Enum
        | TokenKind::Namespace
        | TokenKind::Extension
        | TokenKind::On
        | TokenKind::If
        | TokenKind::Else
        | TokenKind::Switch
        | TokenKind::Case
        | TokenKind::Default
        | TokenKind::While
        | TokenKind::For
        | TokenKind::Do
        | TokenKind::Break
        | TokenKind::Continue
        | TokenKind::Return
        | TokenKind::Throw
        | TokenKind::Try
        | TokenKind::Catch
        | TokenKind::Finally
        | TokenKind::Using
        | TokenKind::With
        | TokenKind::Import
        | TokenKind::Export
        | TokenKind::From
        | TokenKind::As
        | TokenKind::Async
        | TokenKind::Await
        | TokenKind::Yield
        | TokenKind::New
        | TokenKind::This
        | TokenKind::Super
        | TokenKind::Delete
        | TokenKind::In
        | TokenKind::Of
        | TokenKind::Void
        | TokenKind::Is
        | TokenKind::True
        | TokenKind::False
        | TokenKind::Null
        | TokenKind::Public
        | TokenKind::Private
        | TokenKind::Protected
        | TokenKind::Static
        | TokenKind::Abstract
        | TokenKind::Override
        | TokenKind::Readonly
        | TokenKind::Mut
        | TokenKind::Out
        | TokenKind::Keyof
        | TokenKind::Infer
        | TokenKind::Satisfies
        | TokenKind::Meta
        | TokenKind::Unique
        | TokenKind::Declare
        | TokenKind::Native
        | TokenKind::Extends
        | TokenKind::Implements
        | TokenKind::Get
        | TokenKind::Set
        | TokenKind::Constructor
        | TokenKind::Match
        | TokenKind::At
        | TokenKind::Backslash
        | TokenKind::Newline
        | TokenKind::Whitespace
        | TokenKind::DecimalLiteral
        | TokenKind::RawStr => {
            let expr = super::super::parse_primary_expr(s)?;
            Ok(MatchPattern::Literal(expr))
        }
    }
}

fn parse_identifier_match_pattern(s: &mut TokenStream) -> PResult<MatchPattern> {
    let id_range = s.range();
    let name = s.consume_name();
    if s.check(TokenKind::LParen) {
        let payload =
            VariantPayload::Positional(parse_match_list(s, TokenKind::LParen, TokenKind::RParen)?);
        return Ok(MatchPattern::EnumVariant {
            enum_name: None,
            variant_name: name,
            variant_range: id_range,
            payload,
        });
    }
    if s.check(TokenKind::LBrace) {
        let (fields, rest) = parse_match_fields(s)?;
        return Ok(MatchPattern::EnumVariant {
            enum_name: None,
            variant_name: name,
            variant_range: id_range,
            payload: VariantPayload::Named { fields, rest },
        });
    }

    if s.check(TokenKind::Dot) {
        let id_expr = s.expr(id_range, vn_core::ast::ExprKind::Identifier { name });
        s.advance();
        let prop_name = s.consume_name();
        let prop_range = s.prev_range();
        if s.check(TokenKind::LParen) {
            let payload = VariantPayload::Positional(parse_match_list(
                s,
                TokenKind::LParen,
                TokenKind::RParen,
            )?);
            return Ok(MatchPattern::EnumVariant {
                enum_name: Some(name),
                variant_name: prop_name,
                variant_range: prop_range,
                payload,
            });
        }
        if s.check(TokenKind::LBrace) {
            let (fields, rest) = parse_match_fields(s)?;
            return Ok(MatchPattern::EnumVariant {
                enum_name: Some(name),
                variant_name: prop_name,
                variant_range: prop_range,
                payload: VariantPayload::Named { fields, rest },
            });
        }
        let prop_expr = s.expr(
            prop_range,
            vn_core::ast::ExprKind::Identifier { name: prop_name },
        );
        let expr = s.expr(
            id_range.to(prop_range),
            vn_core::ast::ExprKind::Member {
                object: id_expr,
                property: prop_expr,
                computed: false,
                optional: false,
            },
        );
        return Ok(MatchPattern::Literal(expr));
    }
    Ok(MatchPattern::Identifier {
        name,
        range: id_range,
    })
}
