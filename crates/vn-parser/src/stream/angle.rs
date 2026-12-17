use super::TokenStream;
use crate::error::{PResult, ParseError};
use vn_core::TokenKind;

impl TokenStream {
    pub fn eat_rangle(&mut self) -> bool {
        if self.piece > 0 {
            if self.kind() != TokenKind::RAngle {
                return false;
            }
            self.advance();
            return true;
        }
        match self.token().kind {
            TokenKind::RAngle => {
                self.pos += 1;
                true
            }
            TokenKind::GtGt
            | TokenKind::GtGtGt
            | TokenKind::GtEq
            | TokenKind::GtGtEq
            | TokenKind::GtGtGtEq => {
                self.split_tokens.push(self.token().range.start.offset);
                self.piece = 1;
                true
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
            | TokenKind::LParen
            | TokenKind::RParen
            | TokenKind::LBrace
            | TokenKind::RBrace
            | TokenKind::LBracket
            | TokenKind::RBracket
            | TokenKind::LAngle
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
            | TokenKind::Eq
            | TokenKind::EqEq
            | TokenKind::EqEqEq
            | TokenKind::Bang
            | TokenKind::BangEq
            | TokenKind::BangEqEq
            | TokenKind::LtEq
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
            | TokenKind::Hash
            | TokenKind::Backslash
            | TokenKind::Newline
            | TokenKind::Whitespace
            | TokenKind::Placeholder
            | TokenKind::DecimalLiteral
            | TokenKind::RawStr => false,
        }
    }

    pub fn expect_rangle(&mut self) -> PResult<()> {
        if self.eat_rangle() {
            Ok(())
        } else {
            Err(ParseError::expected(format!(
                "expected `>`, found {}",
                self.describe_current()
            )))
        }
    }

    #[inline]
    pub fn save(&self) -> StreamState {
        StreamState {
            pos: self.pos,
            piece: self.piece,
            splits: self.split_tokens.len(),
            names: self.name_tokens.len(),
            diagnostics: self.errors.len(),
            nodes: self.arena.mark(),
        }
    }

    #[inline]
    pub fn restore(&mut self, state: StreamState) {
        self.pos = state.pos;
        self.piece = state.piece;
        self.split_tokens.truncate(state.splits);
        self.name_tokens.truncate(state.names);
        self.errors.truncate(state.diagnostics);
        self.arena.truncate(state.nodes);
    }
}

#[derive(Clone, Copy)]
pub struct StreamState {
    pos: usize,
    piece: u8,
    splits: usize,
    names: usize,
    diagnostics: usize,
    nodes: vn_core::ast::ArenaMark,
}
