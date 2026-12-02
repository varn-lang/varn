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
    if s.kind() == TokenKind::Hash {
        return parse_hash_pattern(s);
    }
    let range = s.range();
    match s.kind() {
        TokenKind::LBracket => parse_sequence_pattern(s, Sequence::Array),
        TokenKind::LBrace => parse_object_pattern(s),
        TokenKind::LParen => Err(ParseError::invalid(
            "a tuple pattern is written `#[a, b]`: `(a, b)` only groups an expression".to_owned(),
        )),
        TokenKind::DotDotDot => {
            s.advance();
            let inner = parse_pattern(s)?;
            let full_range = s.span_from(range);
            Ok(Pattern::Rest {
                argument: Box::new(inner),
                range: full_range,
            })
        }
        TokenKind::Placeholder => {
            s.advance();
            let full_range = s.span_from(range);
            Ok(Pattern::Identifier {
                name: s.interner.intern(vn_core::TokenKind::Placeholder.as_str()),
                range: full_range,
                origin: vn_core::ast::BindingOrigin::Written,
            })
        }
        TokenKind::EOF
        | TokenKind::Dynamic
        | TokenKind::Identifier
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
        | TokenKind::Declare
        | TokenKind::Native
        | TokenKind::Extends
        | TokenKind::Implements
        | TokenKind::Get
        | TokenKind::Set
        | TokenKind::Constructor
        | TokenKind::Match
        | TokenKind::At
        | TokenKind::Hash
        | TokenKind::Backslash
        | TokenKind::Dollar
        | TokenKind::Backtick
        | TokenKind::Newline
        | TokenKind::Whitespace
        | TokenKind::DecimalLiteral
        | TokenKind::RawStr => {
            let name = s.consume_name();
            let full_range = s.span_from(range);
            Ok(Pattern::Identifier {
                name,
                range: full_range,
                origin: vn_core::ast::BindingOrigin::Written,
            })
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sequence {
    Array,
    Tuple,
}

impl Sequence {
    pub(super) fn closing(self) -> TokenKind {
        match self {
            Self::Array => TokenKind::RBracket,
            Self::Tuple => TokenKind::RBracket,
        }
    }
}
