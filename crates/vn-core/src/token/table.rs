use super::kind::TokenKind;

macro_rules! token_table {
    (
        keywords { $($kw_kind:ident => $kw_text:literal,)* }
        punctuation { $($p_kind:ident => $p_text:literal,)* }
        named { $($n_kind:ident => $n_text:literal,)* }
        unnamed { $($u_kind:ident,)* }
    ) => {
        impl TokenKind {
            pub const KEYWORDS: &'static [(TokenKind, &'static str)] =
                &[$((TokenKind::$kw_kind, $kw_text),)*];

            pub const PUNCTUATION: &'static [(TokenKind, &'static str)] =
                &[$((TokenKind::$p_kind, $p_text),)*];

            pub fn keyword(text: &str) -> Option<TokenKind> {
                match text {
                    $($kw_text => Some(TokenKind::$kw_kind),)*
                    _ => None,
                }
            }

            pub const fn keyword_text(self) -> Option<&'static str> {
                match self {
                    $(TokenKind::$kw_kind => Some($kw_text),)*
                    $(TokenKind::$p_kind)|* $(| TokenKind::$n_kind)* $(| TokenKind::$u_kind)* => None,
                }
            }

            pub const fn punctuation_text(self) -> Option<&'static str> {
                match self {
                    $(TokenKind::$p_kind => Some($p_text),)*
                    $(TokenKind::$kw_kind)|* $(| TokenKind::$n_kind)* $(| TokenKind::$u_kind)* => None,
                }
            }

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(TokenKind::$kw_kind => $kw_text,)*
                    $(TokenKind::$p_kind => $p_text,)*
                    $(TokenKind::$n_kind => $n_text,)*
                    $(TokenKind::$u_kind)|* => crate::UNKNOWN,
                }
            }
        }
    };
}

token_table! {
    keywords {
        Let => "let",
        Const => "const",
        Var => "var",
        Function => "function",
        Class => "class",
        Struct => "struct",
        Interface => "interface",
        Type => "type",
        Enum => "enum",
        Namespace => "namespace",
        Extension => "extension",
        On => "on",
        If => "if",
        Else => "else",
        Switch => "switch",
        Case => "case",
        Default => "default",
        While => "while",
        For => "for",
        Do => "do",
        Break => "break",
        Continue => "continue",
        Return => "return",
        Throw => "throw",
        Try => "try",
        Catch => "catch",
        Finally => "finally",
        Using => "using",
        With => "with",
        Import => "import",
        Export => "export",
        From => "from",
        As => "as",
        Async => "async",
        Await => "await",
        Yield => "yield",
        New => "new",
        This => "this",
        Super => "super",
        Delete => "delete",
        In => "in",
        Of => "of",
        Void => "void",
        Is => "is",
        True => "true",
        False => "false",
        Null => "null",
        Public => "public",
        Private => "private",
        Protected => "protected",
        Static => "static",
        Abstract => "abstract",
        Override => "override",
        Readonly => "readonly",
        Mut => "mut",
        Out => "out",
        Declare => "declare",
        Native => "native",
        Extends => "extends",
        Implements => "implements",
        Get => "get",
        Set => "set",
        Constructor => "constructor",
        Match => "match",
        Placeholder => "_",
    }
    punctuation {
        LParen => "(",
        RParen => ")",
        LBrace => "{",
        RBrace => "}",
        LBracket => "[",
        RBracket => "]",
        LAngle => "<",
        RAngle => ">",
        Semicolon => ";",
        Comma => ",",
        Dot => ".",
        DotDot => "..",
        DotDotDot => "...",
        DotDotEq => "..=",
        Colon => ":",
        ColonColon => "::",
        Question => "?",
        QuestionDot => "?.",
        QuestionQuestion => "??",
        Plus => "+",
        PlusPlus => "++",
        PlusEq => "+=",
        Minus => "-",
        MinusMinus => "--",
        MinusEq => "-=",
        Star => "*",
        StarStar => "**",
        StarEq => "*=",
        Slash => "/",
        SlashEq => "/=",
        Percent => "%",
        PercentEq => "%=",
        Amp => "&",
        AmpAmp => "&&",
        AmpEq => "&=",
        Pipe => "|",
        PipePipe => "||",
        PipeEq => "|=",
        PipeGt => "|>",
        Caret => "^",
        CaretEq => "^=",
        Tilde => "~",
        Eq => "=",
        EqEq => "==",
        EqEqEq => "===",
        Bang => "!",
        BangEq => "!=",
        BangEqEq => "!==",
        LtEq => "<=",
        GtEq => ">=",
        Arrow => "->",
        FatArrow => "=>",
        At => "@",
        QuestionLBracket => "?.[",
        QuestionQuestionEq => "??=",
        StarStarEq => "**=",
        AmpAmpEq => "&&=",
        PipePipeEq => "||=",
        LtLt => "<<",
        LtLtEq => "<<=",
        GtGt => ">>",
        GtGtEq => ">>=",
        GtGtGt => ">>>",
        GtGtGtEq => ">>>=",
        Hash => "#",
        Backslash => "\\",
    }
    named {
        EOF => "",
        Identifier => "identifier",
        IntegerLiteral => "integer",
        FloatLiteral => "float",
        BigIntLiteral => "bigint",
        DecimalLiteral => "decimal",
        Str => "str",
        Char => "char",
        RawStr => "string",
    }
    unnamed {
        Dynamic,
        BinaryLiteral,
        OctalLiteral,
        HexLiteral,
        Template,
        TemplateHead,
        TemplateMiddle,
        TemplateTail,
        RegularExpression,
        Newline,
        Whitespace,
    }
}
