use super::kind::TokenKind;
use super::word_class::WordClass;

impl TokenKind {
    pub fn angle_pieces(self) -> &'static [TokenKind] {
        const R: TokenKind = TokenKind::RAngle;
        const E: TokenKind = TokenKind::Eq;
        if self == TokenKind::GtGt {
            &[R, R]
        } else if self == TokenKind::GtGtGt {
            &[R, R, R]
        } else if self == TokenKind::GtEq {
            &[R, E]
        } else if self == TokenKind::GtGtEq {
            &[R, R, E]
        } else if self == TokenKind::GtGtGtEq {
            &[R, R, R, E]
        } else {
            &[]
        }
    }

    pub const fn is_keyword(self) -> bool {
        self.word_class().is_some()
    }

    pub const fn is_reserved(self) -> bool {
        matches!(self.word_class(), Some(WordClass::Reserved))
    }

    pub fn is_literal(self) -> bool {
        use TokenKind::*;
        matches!(
            self,
            IntegerLiteral
                | FloatLiteral
                | BinaryLiteral
                | OctalLiteral
                | HexLiteral
                | BigIntLiteral
                | DecimalLiteral
                | Str
                | RawStr
                | Char
                | Template
                | TemplateHead
                | TemplateMiddle
                | TemplateTail
                | RegularExpression
                | True
                | False
                | Null
        )
    }

    pub fn starts_statement(self) -> bool {
        use TokenKind::*;
        matches!(
            self,
            If | While
                | For
                | Do
                | Return
                | Throw
                | Try
                | Break
                | Continue
                | Switch
                | Let
                | Const
                | Var
                | Function
                | Class
                | Struct
                | Interface
                | Type
                | Enum
                | Namespace
                | Import
                | Export
                | At
                | LBrace
                | Semicolon
                | Async
                | Declare
                | Abstract
                | Using
        )
    }

    pub const fn can_be_identifier(self) -> bool {
        matches!(self, TokenKind::Identifier) || matches!(self.word_class(), Some(WordClass::Soft))
    }
}
