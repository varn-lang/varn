mod carry;
mod classify;
pub(crate) mod context;
mod modifiers;
mod outline;
mod roles;

pub use carry::{carry, Colored, Painted};

use once_cell::sync::Lazy;
use tower_lsp_f::lsp_types::{SemanticTokenModifiers, SemanticTokenTypes, SemanticTokensLegend};
use vn_core::TokenKind;

use crate::document::DocumentState;

pub static LEGEND: Lazy<SemanticTokensLegend> = Lazy::new(|| SemanticTokensLegend {
    token_types: vec![
        SemanticTokenTypes::Keyword.into(),
        SemanticTokenTypes::Type.into(),
        SemanticTokenTypes::Variable.into(),
        SemanticTokenTypes::Function.into(),
        SemanticTokenTypes::Class.into(),
        SemanticTokenTypes::Parameter.into(),
        SemanticTokenTypes::Property.into(),
        SemanticTokenTypes::Number.into(),
        SemanticTokenTypes::String.into(),
        SemanticTokenTypes::EnumMember.into(),
        SemanticTokenTypes::Namespace.into(),
        SemanticTokenTypes::Interface.into(),
        SemanticTokenTypes::TypeParameter.into(),
        SemanticTokenTypes::Method.into(),
        SemanticTokenTypes::Enum.into(),
        SemanticTokenTypes::Decorator.into(),
        SemanticTokenTypes::Regexp.into(),
    ],
    token_modifiers: vec![
        SemanticTokenModifiers::Declaration.into(),
        SemanticTokenModifiers::Readonly.into(),
        SemanticTokenModifiers::Async.into(),
        SemanticTokenModifiers::Static.into(),
        SemanticTokenModifiers::Abstract.into(),
        SemanticTokenModifiers::Deprecated.into(),
        SemanticTokenModifiers::DefaultLibrary.into(),
    ],
});

pub const TT_KEYWORD: u32 = 0;
pub const TT_TYPE: u32 = 1;
pub const TT_VARIABLE: u32 = 2;
pub const TT_FUNCTION: u32 = 3;
pub const TT_CLASS: u32 = 4;
pub const TT_PARAMETER: u32 = 5;
pub const TT_PROPERTY: u32 = 6;
pub const TT_NUMBER: u32 = 7;
pub const TT_STRING: u32 = 8;
pub const TT_ENUM_MEMBER: u32 = 9;
pub const TT_NAMESPACE: u32 = 10;
pub const TT_INTERFACE: u32 = 11;
pub const TT_TYPE_PARAMETER: u32 = 12;
pub const TT_METHOD: u32 = 13;
pub const TT_ENUM: u32 = 14;
pub const TT_DECORATOR: u32 = 15;
pub const TT_REGEXP: u32 = 16;

pub const MOD_DECLARATION: u32 = 1 << 0;
pub const MOD_READONLY: u32 = 1 << 1;
pub const MOD_ASYNC: u32 = 1 << 2;
pub const MOD_STATIC: u32 = 1 << 3;
pub const MOD_ABSTRACT: u32 = 1 << 4;
pub const MOD_DEPRECATED: u32 = 1 << 5;
pub const MOD_DEFAULT_LIBRARY: u32 = 1 << 6;

struct Utf16Columns<'a> {
    source: &'a str,
    line_starts: Vec<usize>,
    ascii: bool,
}

impl<'a> Utf16Columns<'a> {
    fn of(source: &'a str) -> Self {
        let mut line_starts = vec![0];
        line_starts.extend(
            source
                .bytes()
                .enumerate()
                .filter(|(_, byte)| *byte == b'\n')
                .map(|(index, _)| index + 1),
        );
        Self {
            source,
            line_starts,
            ascii: source.is_ascii(),
        }
    }

    fn range(&self, line: u32, byte_start: usize, byte_len: usize) -> (u32, u32) {
        let line_start = self.line_starts.get(line as usize).copied().unwrap_or(0);
        if self.ascii || byte_start < line_start {
            return (
                (byte_start - line_start.min(byte_start)) as u32,
                byte_len as u32,
            );
        }
        let units = |from: usize, to: usize| {
            self.source
                .get(from..to)
                .map_or(to - from, |text| text.encode_utf16().count()) as u32
        };
        (
            units(line_start, byte_start),
            units(byte_start, (byte_start + byte_len).min(self.source.len())),
        )
    }
}

pub fn build_semantic_tokens(state: &DocumentState) -> Painted {
    let tokens = &state.tokens;
    let mut result = Vec::with_capacity(tokens.len());
    let columns = Utf16Columns::of(&state.source);
    let declarations = modifiers::DeclarationIndex::build(state);

    for (i, tok) in tokens.iter().enumerate() {
        let colorable = tok.kind == TokenKind::Identifier
            || tok.kind.is_keyword()
            || matches!(tok.kind, TokenKind::Mut | TokenKind::Out)
            || tok.kind.is_literal()
            || tok.kind == TokenKind::RegularExpression
            || matches!(
                tok.kind,
                TokenKind::Arrow | TokenKind::FatArrow | TokenKind::PipeGt
            );
        if !colorable {
            continue;
        }

        let context = context::TokenContext::of(state, &declarations, i);
        let resolved = classify::resolve_token(state, tok, &context);
        let token_type = match resolved {
            Some(token_type) => token_type,
            None => match declarations.symbol_at(tok.offset) {
                Some(id) => classify::declared_tt(state, state.db.bind.arena.get(id)),
                None => match outline::guess(state, &declarations, tok, &context) {
                    Some(token_type) => token_type,
                    None => continue,
                },
            },
        };

        let (emit_col, emit_len) = match tok.kind {
            TokenKind::TemplateHead => (tok.col, tok.length.saturating_sub(2)),
            TokenKind::TemplateMiddle => (tok.col + 1, tok.length.saturating_sub(3)),
            TokenKind::TemplateTail => (tok.col + 1, tok.length.saturating_sub(1)),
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
            | TokenKind::RegularExpression
            | TokenKind::LParen
            | TokenKind::RParen
            | TokenKind::LBrace
            | TokenKind::RBrace
            | TokenKind::LBracket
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
            | TokenKind::Hash
            | TokenKind::Backslash
            | TokenKind::Newline
            | TokenKind::Whitespace
            | TokenKind::Placeholder
            | TokenKind::DecimalLiteral
            | TokenKind::RawStr => (tok.col, tok.length),
        };
        let byte_start = tok.offset as usize + (emit_col - tok.col) as usize;
        let bytes = emit_len;
        let (emit_col, emit_len) = columns.range(tok.line, byte_start, bytes as usize);
        if emit_len == 0 {
            continue;
        }

        let modifier = modifiers::modifiers_of(state, &declarations, i, tok, &context);

        let line_start = columns.line_starts.get(tok.line as usize).copied();
        result.push(Colored {
            line: tok.line,
            col: emit_col,
            len: emit_len,
            at: byte_start.saturating_sub(line_start.unwrap_or(0)) as u32,
            bytes,
            kind: token_type,
            modifiers: modifier,
        });
    }

    Painted {
        source: state.source.as_str().into(),
        tokens: result,
    }
}
