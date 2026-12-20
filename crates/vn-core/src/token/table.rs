use super::kind::TokenKind;
use super::precedence::Prec;
use super::word_class::WordClass;
use crate::ast::operators::{AssignOp, LogicalOp};
use crate::BinOp;

macro_rules! present {
    () => {
        None
    };
    ($value:expr) => {
        Some($value)
    };
}

macro_rules! token_table {
    (
        reserved { $($r_kind:ident => $r_text:literal $(binary($r_b:ident))? $(logical($r_l:ident))? $(assign($r_a:expr))? $(left($r_lp:ident))? $(right($r_rp:ident))?,)* }
        soft { $($s_kind:ident => $s_text:literal,)* }
        punctuation { $($p_kind:ident => $p_text:literal $(binary($p_b:ident))? $(logical($p_l:ident))? $(assign($p_a:expr))? $(left($p_lp:ident))? $(right($p_rp:ident))?,)* }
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

            pub const fn binary_op(self) -> Option<BinOp> {
                match self {
                    $(TokenKind::$r_kind => present!($(BinOp::$r_b)?),)*
                    $(TokenKind::$p_kind => present!($(BinOp::$p_b)?),)*
                    $(TokenKind::$s_kind)|* $(| TokenKind::$n_kind)* $(| TokenKind::$u_kind)* => None,
                }
            }

            pub const fn logical_op(self) -> Option<LogicalOp> {
                match self {
                    $(TokenKind::$r_kind => present!($(LogicalOp::$r_l)?),)*
                    $(TokenKind::$p_kind => present!($(LogicalOp::$p_l)?),)*
                    $(TokenKind::$s_kind)|* $(| TokenKind::$n_kind)* $(| TokenKind::$u_kind)* => None,
                }
            }

            pub const fn assign_op(self) -> Option<AssignOp> {
                match self {
                    $(TokenKind::$r_kind => present!($($r_a)?),)*
                    $(TokenKind::$p_kind => present!($($p_a)?),)*
                    $(TokenKind::$s_kind)|* $(| TokenKind::$n_kind)* $(| TokenKind::$u_kind)* => None,
                }
            }

            pub const fn binary_prec(self) -> Option<(Prec, bool)> {
                match self {
                    $(TokenKind::$r_kind => present!($((Prec::$r_lp, false))? $((Prec::$r_rp, true))?),)*
                    $(TokenKind::$p_kind => present!($((Prec::$p_lp, false))? $((Prec::$p_rp, true))?),)*
                    $(TokenKind::$s_kind)|* $(| TokenKind::$n_kind)* $(| TokenKind::$u_kind)* => None,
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
        In => "in" binary(In) left(Relational),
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
        LAngle => "<" binary(Lt) left(Relational),
        RAngle => ">" binary(Gt) left(Relational),
        Semicolon => ";",
        Comma => ",",
        Dot => ".",
        DotDot => ".." left(Range),
        DotDotDot => "...",
        DotDotEq => "..=" left(Range),
        Colon => ":",
        ColonColon => "::",
        Question => "?",
        QuestionDot => "?.",
        QuestionQuestion => "??" logical(Nullish) left(NullCoalesce),
        Plus => "+" binary(Add) left(Additive),
        PlusPlus => "++",
        PlusEq => "+=" assign(AssignOp::Compound(BinOp::Add)),
        Minus => "-" binary(Sub) left(Additive),
        MinusMinus => "--",
        MinusEq => "-=" assign(AssignOp::Compound(BinOp::Sub)),
        Star => "*" binary(Mul) left(Multiplicative),
        StarStar => "**" binary(Pow) right(Exponent),
        StarEq => "*=" assign(AssignOp::Compound(BinOp::Mul)),
        Slash => "/" binary(Div) left(Multiplicative),
        SlashEq => "/=" assign(AssignOp::Compound(BinOp::Div)),
        Percent => "%" binary(Mod) left(Multiplicative),
        PercentEq => "%=" assign(AssignOp::Compound(BinOp::Mod)),
        Amp => "&" binary(BitAnd) left(BitwiseAnd),
        AmpAmp => "&&" logical(And) left(LogicalAnd),
        AmpEq => "&=" assign(AssignOp::Compound(BinOp::BitAnd)),
        Pipe => "|" binary(BitOr) left(BitwiseOr),
        PipePipe => "||" logical(Or) left(LogicalOr),
        PipeEq => "|=" assign(AssignOp::Compound(BinOp::BitOr)),
        PipeGt => "|>" left(Pipe),
        Caret => "^" binary(BitXor) left(BitwiseXor),
        CaretEq => "^=" assign(AssignOp::Compound(BinOp::BitXor)),
        Tilde => "~",
        Eq => "=" assign(AssignOp::Assign),
        EqEq => "==" binary(Eq) left(Equality),
        EqEqEq => "===" binary(Eq) left(Equality),
        Bang => "!",
        BangEq => "!=" binary(Ne) left(Equality),
        BangEqEq => "!==" binary(Ne) left(Equality),
        LtEq => "<=" binary(Le) left(Relational),
        GtEq => ">=" binary(Ge) left(Relational),
        Arrow => "->",
        FatArrow => "=>",
        At => "@",
        QuestionLBracket => "?.[",
        QuestionQuestionEq => "??=" assign(AssignOp::Logical(LogicalOp::Nullish)),
        StarStarEq => "**=" assign(AssignOp::Compound(BinOp::Pow)),
        AmpAmpEq => "&&=" assign(AssignOp::Logical(LogicalOp::And)),
        PipePipeEq => "||=" assign(AssignOp::Logical(LogicalOp::Or)),
        LtLt => "<<" binary(Shl) left(Shift),
        LtLtEq => "<<=" assign(AssignOp::Compound(BinOp::Shl)),
        GtGt => ">>" binary(Shr) left(Shift),
        GtGtEq => ">>=" assign(AssignOp::Compound(BinOp::Shr)),
        GtGtGt => ">>>" binary(Ushr) left(Shift),
        GtGtGtEq => ">>>=" assign(AssignOp::Compound(BinOp::Ushr)),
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
