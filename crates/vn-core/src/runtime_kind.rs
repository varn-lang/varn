#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[repr(u8)]
pub enum RuntimeKind {
    Null = 0,
    Bool,
    Int,
    Float,
    Str,
    BigInt,
    Decimal,
    Char,
    Array,
    Map,
    Set,
    Tuple,
    Object,
    Class,
    Function,
    GeneratorCursor,
    Task,
    Range,
    Enum,
    Opaque,
    TaskHandle,
    Bytes,
    AsyncGeneratorCursor,
    U64,
    F32,
    I8,
    I16,
    I32,
    U8,
    U16,
    U32,
    Variant,
    Unique,
}

impl RuntimeKind {
    pub const fn of_num(kind: crate::NumKind) -> Self {
        match kind {
            crate::NumKind::Int(crate::IntKind::U64) => Self::U64,
            crate::NumKind::Int(
                crate::IntKind::I8
                | crate::IntKind::I16
                | crate::IntKind::I32
                | crate::IntKind::I64
                | crate::IntKind::U8
                | crate::IntKind::U16
                | crate::IntKind::U32,
            ) => Self::Int,
            crate::NumKind::Float(crate::FloatKind::F32) => Self::F32,
            crate::NumKind::Float(crate::FloatKind::F64) => Self::Float,
        }
    }

    pub const fn storage_of_num(kind: crate::NumKind) -> Self {
        match kind {
            crate::NumKind::Int(crate::IntKind::I8) => Self::I8,
            crate::NumKind::Int(crate::IntKind::I16) => Self::I16,
            crate::NumKind::Int(crate::IntKind::I32) => Self::I32,
            crate::NumKind::Int(crate::IntKind::U8) => Self::U8,
            crate::NumKind::Int(crate::IntKind::U16) => Self::U16,
            crate::NumKind::Int(crate::IntKind::U32) => Self::U32,
            crate::NumKind::Int(crate::IntKind::I64 | crate::IntKind::U64)
            | crate::NumKind::Float(_) => Self::of_num(kind),
        }
    }

    pub const fn narrow_int(self) -> Option<crate::IntKind> {
        match self {
            Self::I8 => Some(crate::IntKind::I8),
            Self::I16 => Some(crate::IntKind::I16),
            Self::I32 => Some(crate::IntKind::I32),
            Self::U8 => Some(crate::IntKind::U8),
            Self::U16 => Some(crate::IntKind::U16),
            Self::U32 => Some(crate::IntKind::U32),
            Self::Null
            | Self::Bool
            | Self::Int
            | Self::Float
            | Self::Str
            | Self::BigInt
            | Self::Decimal
            | Self::Char
            | Self::Array
            | Self::Map
            | Self::Set
            | Self::Tuple
            | Self::Object
            | Self::Class
            | Self::Function
            | Self::GeneratorCursor
            | Self::Task
            | Self::Range
            | Self::Enum
            | Self::Opaque
            | Self::TaskHandle
            | Self::Bytes
            | Self::AsyncGeneratorCursor
            | Self::U64
            | Self::F32
            | Self::Variant
            | Self::Unique => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool => "bool",
            Self::Int => "int",
            Self::Float => "float",
            Self::Str => "str",
            Self::BigInt => "bigint",
            Self::Decimal => "decimal",
            Self::Char => "char",
            Self::Array => "Array",
            Self::Map => "Map",
            Self::Set => "Set",
            Self::Tuple => "Tuple",
            Self::Object => "object",
            Self::Class => "class",
            Self::Function => "function",
            Self::GeneratorCursor => "GeneratorCursor",
            Self::Task => "Task",
            Self::Range => "Range",
            Self::Enum => "enum",
            Self::Opaque => "opaque",
            Self::TaskHandle => "TaskHandle",
            Self::Bytes => "Bytes",
            Self::AsyncGeneratorCursor => "AsyncGeneratorCursor",
            Self::U64 => "u64",
            Self::F32 => "f32",
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::Variant => "enum",
            Self::Unique => "unique",
        }
    }
}

impl RuntimeKind {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Null),
            1 => Some(Self::Bool),
            2 => Some(Self::Int),
            3 => Some(Self::Float),
            4 => Some(Self::Str),
            5 => Some(Self::BigInt),
            6 => Some(Self::Decimal),
            7 => Some(Self::Char),
            8 => Some(Self::Array),
            9 => Some(Self::Map),
            10 => Some(Self::Set),
            11 => Some(Self::Tuple),
            12 => Some(Self::Object),
            13 => Some(Self::Class),
            14 => Some(Self::Function),
            15 => Some(Self::GeneratorCursor),
            16 => Some(Self::Task),
            17 => Some(Self::Range),
            18 => Some(Self::Enum),
            19 => Some(Self::Opaque),
            20 => Some(Self::TaskHandle),
            21 => Some(Self::Bytes),
            22 => Some(Self::AsyncGeneratorCursor),
            23 => Some(Self::U64),
            24 => Some(Self::F32),
            25 => Some(Self::I8),
            26 => Some(Self::I16),
            27 => Some(Self::I32),
            28 => Some(Self::U8),
            29 => Some(Self::U16),
            30 => Some(Self::U32),
            31 => Some(Self::Variant),
            32 => Some(Self::Unique),
            _ => None,
        }
    }

    pub const COUNT: usize = Self::Unique as usize + 1;

    pub fn named(name: &str) -> Option<Self> {
        (0..Self::COUNT as u8)
            .filter_map(Self::from_u8)
            .find(|k| k.name() == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct FieldKind {
    pub kind: RuntimeKind,
    pub nullable: bool,
}

impl FieldKind {
    const NULLABLE_BIT: u8 = 0x80;

    pub const fn exact(kind: RuntimeKind) -> Self {
        Self {
            kind,
            nullable: false,
        }
    }

    pub const fn nullable(kind: RuntimeKind) -> Self {
        Self {
            kind,
            nullable: true,
        }
    }

    pub const fn encode(field: Option<Self>) -> u8 {
        match field {
            Some(Self {
                kind,
                nullable: false,
            }) => kind as u8,
            Some(Self {
                kind,
                nullable: true,
            }) => kind as u8 | Self::NULLABLE_BIT,
            None => u8::MAX,
        }
    }

    pub const fn decode(raw: u8) -> Option<Self> {
        match RuntimeKind::from_u8(raw & !Self::NULLABLE_BIT) {
            Some(kind) => Some(Self {
                kind,
                nullable: raw & Self::NULLABLE_BIT != 0,
            }),
            None => None,
        }
    }
}

impl std::fmt::Display for FieldKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.kind.name())?;
        if self.nullable {
            f.write_str("?")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FieldAccess {
    Slot,
    Variant,
    Record(Option<FieldKind>),
    Compact(Option<FieldKind>),
}

impl FieldAccess {
    const UNTYPED_RECORD: u8 = u8::MAX - 1;
    const VARIANT: u8 = u8::MAX - 2;
    const RECORD_BIT: u8 = 0x40;

    pub fn encode(self) -> u8 {
        match self {
            Self::Slot => 0,
            Self::Variant => Self::VARIANT,
            Self::Record(None) => Self::UNTYPED_RECORD,
            Self::Record(Some(field)) => FieldKind::encode(Some(field)) | Self::RECORD_BIT,
            Self::Compact(kind) => {
                debug_assert!(
                    kind.is_none_or(|field| field.kind != RuntimeKind::Null),
                    "a field is never laid out as null"
                );
                FieldKind::encode(kind)
            }
        }
    }

    pub const fn decode(raw: u8) -> Self {
        if raw == 0 {
            Self::Slot
        } else if raw == Self::VARIANT {
            Self::Variant
        } else if raw == Self::UNTYPED_RECORD {
            Self::Record(None)
        } else if raw != u8::MAX && raw & Self::RECORD_BIT != 0 {
            Self::Record(FieldKind::decode(raw & !Self::RECORD_BIT))
        } else {
            Self::Compact(FieldKind::decode(raw))
        }
    }
}

impl std::fmt::Display for RuntimeKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}
