use crate::stream::TokenStream;
use vn_core::ast::operators::{Modifiers, Visibility};
use vn_core::TokenKind;

fn reject_repeat(s: &mut TokenStream, what: &str) {
    let message = if what == "visibility" {
        "a member has one visibility: remove the extra `public`, `private` or `protected`"
            .to_owned()
    } else {
        format!("the modifier `{what}` is written twice: remove one")
    };
    s.push_diagnostic(vn_core::ErrorCode::InvalidStatement, message, s.range());
}

pub(super) fn parse_member_mods(s: &mut TokenStream) -> Modifiers {
    let mut mods = Modifiers::default();
    loop {
        let kind = s.kind();

        if kind.is_keyword()
            || matches!(
                kind,
                TokenKind::Async
                    | TokenKind::Readonly
                    | TokenKind::Mut
                    | TokenKind::Out
                    | TokenKind::Keyof
                    | TokenKind::Infer
                    | TokenKind::Satisfies
                    | TokenKind::Meta
                    | TokenKind::Unique
                    | TokenKind::Declare
            )
        {
            let nk = s.peek_kind(1);
            if nk == TokenKind::LParen || nk == TokenKind::Colon || nk == TokenKind::Semicolon {
                break;
            }
        }

        match kind {
            TokenKind::Public => {
                if mods.visibility.is_some() {
                    reject_repeat(s, "visibility");
                }
                mods.visibility = Some(Visibility::Public);
                s.advance();
            }
            TokenKind::Private => {
                if mods.visibility.is_some() {
                    reject_repeat(s, "visibility");
                }
                mods.visibility = Some(Visibility::Private);
                s.advance();
            }
            TokenKind::Protected => {
                if mods.visibility.is_some() {
                    reject_repeat(s, "visibility");
                }
                mods.visibility = Some(Visibility::Protected);
                s.advance();
            }
            TokenKind::Static => {
                if mods.is_static {
                    reject_repeat(s, "static");
                }
                mods.is_static = true;
                s.advance();
            }
            TokenKind::Abstract => {
                if mods.is_abstract {
                    reject_repeat(s, "abstract");
                }
                mods.is_abstract = true;
                s.advance();
            }
            TokenKind::Override => {
                if mods.is_override {
                    reject_repeat(s, "override");
                }
                mods.is_override = true;
                s.advance();
            }
            TokenKind::Readonly => {
                s.push_error(vn_core::ForeignForm::ReadonlyField.message(), s.range());
                s.advance();
            }
            TokenKind::Mut => {
                if mods.is_mut {
                    reject_repeat(s, "mut");
                }
                mods.is_mut = true;
                s.advance();
            }
            TokenKind::Declare => {
                if mods.is_declare {
                    reject_repeat(s, "declare");
                }
                mods.is_declare = true;
                s.advance();
            }
            TokenKind::Async => {
                if mods.is_async {
                    reject_repeat(s, "async");
                }
                mods.is_async = true;
                s.advance();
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
            | TokenKind::Native
            | TokenKind::Out
            | TokenKind::Keyof
            | TokenKind::Infer
            | TokenKind::Satisfies
            | TokenKind::Meta
            | TokenKind::Unique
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
            | TokenKind::RawStr => break,
        }
    }

    let is_generator = s.eat(TokenKind::Star);
    mods.is_generator = is_generator;
    mods
}
