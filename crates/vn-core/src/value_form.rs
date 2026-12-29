use crate::RuntimeKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum ValueForm {
    Null = 0,
    Bool,
    Int,
    Float,
    Char,
    U64,
    F32,
    PlainEnum,
    Text,
    EnumCell,
    Instance,
    Array,
    Map,
    Set,
    Bytes,
    Decimal,
    BigInt,
}

impl ValueForm {
    pub const ALL: [ValueForm; 17] = [
        ValueForm::Null,
        ValueForm::Bool,
        ValueForm::Int,
        ValueForm::Float,
        ValueForm::Char,
        ValueForm::U64,
        ValueForm::F32,
        ValueForm::PlainEnum,
        ValueForm::Text,
        ValueForm::EnumCell,
        ValueForm::Instance,
        ValueForm::Array,
        ValueForm::Map,
        ValueForm::Set,
        ValueForm::Bytes,
        ValueForm::Decimal,
        ValueForm::BigInt,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            ValueForm::Null => "null",
            ValueForm::Bool => "bool",
            ValueForm::Int => "int",
            ValueForm::Float => "float",
            ValueForm::Char => "char",
            ValueForm::U64 => "u64",
            ValueForm::F32 => "f32",
            ValueForm::PlainEnum => "plain-enum",
            ValueForm::Text => "text",
            ValueForm::EnumCell => "enum-cell",
            ValueForm::Instance => "instance",
            ValueForm::Array => "array",
            ValueForm::Map => "map",
            ValueForm::Set => "set",
            ValueForm::Bytes => "bytes",
            ValueForm::Decimal => "decimal",
            ValueForm::BigInt => "bigint",
        }
    }

    pub const fn is_inline(self) -> bool {
        (self as u8) < ValueForm::Text as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum KindQuery {
    Exactly(RuntimeKind),
    Form(ValueForm),
}

impl KindQuery {
    const FORM_BIT: u8 = 0x80;

    pub const fn bits(self) -> u8 {
        match self {
            KindQuery::Exactly(kind) => kind as u8,
            KindQuery::Form(form) => form as u8 | Self::FORM_BIT,
        }
    }

    pub fn from_bits(bits: u8) -> Option<Self> {
        if bits & Self::FORM_BIT == 0 {
            return RuntimeKind::from_u8(bits).map(KindQuery::Exactly);
        }
        ValueForm::ALL
            .into_iter()
            .find(|form| *form as u8 == bits & !Self::FORM_BIT)
            .map(KindQuery::Form)
    }

    pub const fn name(self) -> &'static str {
        match self {
            KindQuery::Exactly(kind) => kind.name(),
            KindQuery::Form(form) => form.name(),
        }
    }
}
