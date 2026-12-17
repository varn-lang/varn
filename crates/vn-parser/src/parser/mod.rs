use crate::error::PResult;
pub mod decls;
mod params;
mod patterns;
mod stmt_decls;
mod stmts;

pub use params::parse_params;
pub use stmts::parse_block;

use crate::stream::TokenStream;
use crate::ParseProfile;
use std::sync::Arc;
#[cfg(feature = "profiling")]
use std::time::Instant;
use vn_core::ast::Program;
use vn_core::TokenKind;

pub struct Parser {
    pub stream: TokenStream,
    pub diagnostics: vn_core::DiagnosticBag,
}

impl std::ops::Deref for Parser {
    type Target = TokenStream;
    fn deref(&self) -> &TokenStream {
        &self.stream
    }
}

impl std::ops::DerefMut for Parser {
    fn deref_mut(&mut self) -> &mut TokenStream {
        &mut self.stream
    }
}

impl Parser {
    pub fn new(
        tokens: Vec<vn_core::Token>,
        lexeme_buf: Arc<[u8]>,
        filename: Arc<str>,
        interner: vn_core::AtomInterner,
        trivia: &[vn_core::Trivia],
    ) -> Self {
        let docs = trivia
            .iter()
            .filter_map(|item| match &item.kind {
                vn_core::TriviaKind::Doc(text) => Some(vn_core::ast::DocBlock {
                    range: item.range,
                    text: text.clone(),
                }),
                vn_core::TriviaKind::Line | vn_core::TriviaKind::Block => None,
            })
            .collect();
        Parser {
            stream: TokenStream::new(tokens, lexeme_buf, filename, interner, docs),
            diagnostics: vn_core::DiagnosticBag::new(),
        }
    }

    pub fn parse_program(&mut self) -> Result<Program, vn_core::DiagnosticBag> {
        let (prog, errs, _) = self.parse_program_partial_with_profile();
        if errs.is_empty() {
            Ok(prog)
        } else {
            Err(errs)
        }
    }

    pub fn parse_program_with_profile(
        &mut self,
    ) -> Result<(Program, ParseProfile), vn_core::DiagnosticBag> {
        let (prog, errs, profile) = self.parse_program_partial_with_profile();
        if errs.is_empty() {
            Ok((prog, profile))
        } else {
            Err(errs)
        }
    }

    pub fn parse_program_partial(&mut self) -> (Program, vn_core::DiagnosticBag) {
        let (prog, errs, _) = self.parse_program_partial_with_profile();
        (prog, errs)
    }

    pub fn parse_program_partial_with_profile(
        &mut self,
    ) -> (Program, vn_core::DiagnosticBag, ParseProfile) {
        let range = self.stream.range();
        let mut body = vec![];
        #[cfg(feature = "profiling")]
        let started = Instant::now();

        while !self.stream.is_eof() {
            let stmt_start = self.stream.range();
            let loop_entry = self.stream.pos();
            match self.parse_stmt_or_decl() {
                Ok(stmt) => body.push(stmt),
                Err(msg) => {
                    self.diagnostics.push(
                        vn_core::Diagnostic::error(msg.code, msg.message)
                            .with_range(self.stream.range())
                            .with_file(self.stream.filename.clone()),
                    );
                    self.recover(stmt_start);

                    if self.stream.pos() == loop_entry && !self.stream.is_eof() {
                        self.stream.advance();
                    }

                    let recovered = self.stream.span_from(stmt_start);
                    let stmt = self.stream.stmt(recovered, vn_core::ast::StmtKind::Error);
                    body.push(stmt);
                }
            }
        }
        #[cfg(feature = "profiling")]
        {
            self.stream.profile.program_loop += started.elapsed();
        }

        let mut hoisted = self.stream.hoist_regex_literals();
        if !hoisted.is_empty() {
            hoisted.append(&mut body);
            body = hoisted;
        }

        self.diagnostics
            .extend(std::mem::take(&mut self.stream.errors));
        let errors = self.diagnostics.clone();
        let profile = self.stream.profile.clone();

        let mut split_tokens = std::mem::take(&mut self.stream.split_tokens);
        split_tokens.sort_unstable();
        split_tokens.dedup();
        let mut name_tokens = std::mem::take(&mut self.stream.name_tokens);
        name_tokens.sort_unstable();
        name_tokens.dedup();
        let prog = Program {
            filename: self.stream.filename.clone(),
            body,
            range,
            split_tokens,
            name_tokens,
            docs: self.stream.take_docs(),
        };
        (prog, errors, profile)
    }

    fn recover(&mut self, start: vn_core::SourceRange) -> vn_core::SourceRange {
        #[cfg(feature = "profiling")]
        let started = Instant::now();
        let mut depth: i32 = 0;
        loop {
            match self.stream.kind() {
                TokenKind::EOF => break,
                TokenKind::Semicolon if depth == 0 => {
                    self.stream.advance();
                    break;
                }
                TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => {
                    depth += 1;
                    self.stream.advance();
                }
                TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => {
                    if depth == 0 {
                        self.stream.advance();
                        break;
                    }
                    depth -= 1;
                    self.stream.advance();
                }
                TokenKind::Function
                | TokenKind::Class
                | TokenKind::Let
                | TokenKind::Const
                | TokenKind::Var
                | TokenKind::Import
                | TokenKind::Export
                | TokenKind::Return
                | TokenKind::If
                | TokenKind::For
                | TokenKind::While
                    if depth == 0 =>
                {
                    break
                }
                TokenKind::Dynamic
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
                | TokenKind::RawStr => {
                    self.stream.advance();
                }
            }
        }
        #[cfg(feature = "profiling")]
        {
            self.stream.profile.recover += started.elapsed();
        }
        self.stream.span_from(start)
    }

    fn parse_stmt_or_decl(&mut self) -> PResult<vn_core::ast::StmtId> {
        #[cfg(feature = "profiling")]
        let started = Instant::now();
        let s = &mut self.stream;
        while s.eat(TokenKind::Semicolon) {}
        if s.is_eof() {
            return Ok(s.stmt(s.range(), vn_core::ast::StmtKind::Empty));
        }
        let parsed = stmts::parse_stmt_or_decl_inner(s);
        #[cfg(feature = "profiling")]
        {
            self.stream.profile.stmt_or_decl += started.elapsed();
        }
        parsed
    }
}
