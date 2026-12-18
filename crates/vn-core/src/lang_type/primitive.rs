use super::*;

impl LangPrimitive {
    pub const INT: Self = Self::Num(crate::NumKind::INT);

    pub const FLOAT: Self = Self::Num(crate::NumKind::FLOAT);

    pub const fn is_ordered(self) -> bool {
        match self {
            Self::Num(_) | Self::BigInt | Self::Decimal | Self::Char | Self::Str => true,
            Self::Bool
            | Self::Null
            | Self::Void
            | Self::Never
            | Self::Unknown
            | Self::Undetermined
            | Self::Error => false,
        }
    }

    pub const fn is_value(self) -> bool {
        match self {
            Self::Bool | Self::Num(_) | Self::BigInt | Self::Decimal | Self::Char | Self::Str => {
                true
            }
            Self::Null
            | Self::Void
            | Self::Never
            | Self::Unknown
            | Self::Undetermined
            | Self::Error => false,
        }
    }

    const COUNT: usize = 9 + NumKind::ALL.len();

    pub const ALL: [Self; Self::COUNT] = {
        const TAIL: [LangPrimitive; 7] = [
            LangPrimitive::BigInt,
            LangPrimitive::Decimal,
            LangPrimitive::Char,
            LangPrimitive::Str,
            LangPrimitive::Void,
            LangPrimitive::Never,
            LangPrimitive::Unknown,
        ];
        let mut out = [Self::Null; Self::COUNT];
        out[1] = Self::Bool;
        let mut i = 0;
        while i < NumKind::ALL.len() {
            out[2 + i] = Self::Num(NumKind::ALL[i]);
            i += 1;
        }
        let mut j = 0;
        while j < TAIL.len() {
            out[2 + NumKind::ALL.len() + j] = TAIL[j];
            j += 1;
        }
        out
    };

    pub const fn name(self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool => "bool",
            Self::Num(k) => k.name(),
            Self::BigInt => "bigint",
            Self::Decimal => "decimal",
            Self::Char => "char",
            Self::Str => "str",
            Self::Void => "void",
            Self::Never => "never",
            Self::Unknown => "unknown",
            Self::Undetermined => "undetermined",
            Self::Error => "error",
        }
    }

    pub fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    const IDENTITY: [(Atom, Option<Atom>, Self); Self::COUNT] = {
        let mut out = [(Atom::of_const(""), None, Self::Null); Self::COUNT];
        let mut i = 0;
        while i < Self::ALL.len() {
            let p = Self::ALL[i];
            let module = match p.core_module() {
                Some(m) => Some(Atom::of_const(m)),
                None => None,
            };
            out[i] = (Atom::of_const(p.name()), module, p);
            i += 1;
        }
        out
    };

    pub fn identify(name: Atom, origin: Option<Atom>) -> Option<Self> {
        let origin = origin?;
        Self::IDENTITY
            .iter()
            .find(|(n, m, _)| *n == name && *m == Some(origin))
            .map(|&(_, _, p)| p)
    }

    pub const fn core_module(self) -> Option<&'static str> {
        match self {
            Self::Bool => Some("core:types/bool"),
            Self::Num(k) => Some(k.core_module()),
            Self::BigInt => Some("core:types/bigint"),
            Self::Decimal => Some("core:types/decimal"),
            Self::Char => Some("core:types/char"),
            Self::Str => Some("core:types/str"),
            Self::Null
            | Self::Void
            | Self::Never
            | Self::Unknown
            | Self::Undetermined
            | Self::Error => None,
        }
    }

    pub const fn is_numeric(self) -> bool {
        matches!(self, Self::Num(_) | Self::BigInt | Self::Decimal)
    }
}

impl std::fmt::Display for LangPrimitive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}
