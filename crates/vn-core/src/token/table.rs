use super::kind::TokenKind;
use super::word_class::WordClass;

macro_rules! token_table {
    (
        reserved { $($r_kind:ident => $r_text:literal,)* }
        soft { $($s_kind:ident => $s_text:literal,)* }
        punctuation { $($p_kind:ident => $p_text:literal,)* }
        named { $($n_kind:ident => $n_text:literal,)* }
        unnamed { $($u_kind:ident,)* }
    ) => {
        impl TokenKind {
            pub const KEYWORDS: &'static [(TokenKind, &'static str)] = &[
                $((TokenKind::$r_kind, $r_text),)*
                $((TokenKind::$s_kind, $s_text),)*
            ];

            pub const PUNCTUATION: &'static [(TokenKind, &'static str)] =
                &[$((TokenKind::$p_kind, $p_text),)*];

            pub fn keyword(text: &str) -> Option<TokenKind> {
                match text {
                    $($r_text => Some(TokenKind::$r_kind),)*
                    $($s_text => Some(TokenKind::$s_kind),)*
                    _ => None,
                }
            }

            pub const fn word_class(self) -> Option<WordClass> {
                match self {
                    $(TokenKind::$r_kind => Some(WordClass::Reserved),)*
                    $(TokenKind::$s_kind => Some(WordClass::Soft),)*
                    $(TokenKind::$p_kind)|* $(| TokenKind::$n_kind)* $(| TokenKind::$u_kind)* => None,
                }
            }

            pub const fn keyword_text(self) -> Option<&'static str> {
                match self {
                    $(TokenKind::$r_kind => Some($r_text),)*
                    $(TokenKind::$s_kind => Some($s_text),)*
                    $(TokenKind::$p_kind)|* $(| TokenKind::$n_kind)* $(| TokenKind::$u_kind)* => None,
                }
            }

            pub const fn punctuation_text(self) -> Option<&'static str> {
                match self {
                    $(TokenKind::$p_kind => Some($p_text),)*
                    $(TokenKind::$r_kind)|* $(| TokenKind::$s_kind)* $(| TokenKind::$n_kind)* $(| TokenKind::$u_kind)* => None,
                }
            }

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(TokenKind::$r_kind => $r_text,)*
                    $(TokenKind::$s_kind => $s_text,)*
                    $(TokenKind::$p_kind => $p_text,)*
                    $(TokenKind::$n_kind => $n_text,)*
                    $(TokenKind::$u_kind)|* => crate::UNKNOWN,
                }
            }
        }
    };
}

token_table! {
    reserved {
        Let => "let",
        Const => "const",
        Var => "var",
        Function => "function",
        Class => "class",
        Struct => "struct",
        Interface => "interface",
        Enum => "enum",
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
        New => "new",
        This => "this",
        Super => "super",
        Delete => "delete",
        In => "in",
        Void => "void",
        True => "true",
        False => "false",
        Null => "null",
        Extends => "extends",
        Implements => "implements",
        Match => "match",
    }
    soft {
        Type => "type",
        Namespace => "namespace",
        Extension => "extension",
        On => "on",
        From => "from",
        As => "as",
        Of => "of",
        Is => "is",
        Static => "static",
        Abstract => "abstract",
        Override => "override",
        Mut => "mut",
        Out => "out",
        Declare => "declare",
        Native => "native",
        Get => "get",
        Set => "set",
        Constructor => "constructor",
        Placeholder => "_",
        Keyof => "keyof",
        Infer => "infer",
        Satisfies => "satisfies",
        Meta => "meta",
        Unique => "unique",
        Async => "async",
        Await => "await",
        Yield => "yield",
        Public => "public",
        Private => "private",
        Protected => "protected",
        Readonly => "readonly",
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
