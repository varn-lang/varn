use crate::{Atom, NumKind};
mod primitive;

pub const TYPE_ALIASES_MODULE: &str = "core:types/aliases";

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[repr(u8)]
pub enum LangPrimitive {
    Null,
    Bool,
    Num(crate::NumKind),
    BigInt,
    Decimal,
    Char,
    Str,
    Void,
    Never,
    Unknown,
    Undetermined,
    Error,
}

crate::named_enum! {
    #[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
    )]
    #[repr(u8)]
    pub enum BuiltinType {
        Array => "Array",
        Map => "Map",
        Set => "Set",
        Range => "Range",
        Bytes => "Bytes",
        Task => "Task",
        TaskHandle => "TaskHandle",
        GeneratorCursor => "GeneratorCursor",
        AsyncGeneratorCursor => "AsyncGeneratorCursor",
        Class => "Class",
        ReadonlyArray => "ReadonlyArray",
        ReadonlyMap => "ReadonlyMap",
        ReadonlySet => "ReadonlySet",
    }
}

impl BuiltinType {
    const IDENTITY: [(Atom, Atom, Self); 13] = {
        let mut out = [(Atom::of_const(""), Atom::of_const(""), Self::Array); 13];
        let mut i = 0;
        while i < Self::ALL.len() {
            let b = Self::ALL[i];
            out[i] = (Atom::of_const(b.name()), Atom::of_const(b.core_module()), b);
            i += 1;
        }
        out
    };

    pub fn identify(name: Atom, origin: Option<Atom>) -> Option<Self> {
        let origin = origin?;
        Self::IDENTITY
            .iter()
            .find(|(n, m, _)| *n == name && *m == origin)
            .map(|&(_, _, b)| b)
    }

    pub const fn runtime_kind(self) -> crate::RuntimeKind {
        use crate::RuntimeKind as K;
        match self {
            Self::Array => K::Array,
            Self::Map => K::Map,
            Self::Set => K::Set,
            Self::Range => K::Range,
            Self::Bytes => K::Bytes,
            Self::Task => K::Task,
            Self::TaskHandle => K::TaskHandle,
            Self::GeneratorCursor => K::GeneratorCursor,
            Self::AsyncGeneratorCursor => K::AsyncGeneratorCursor,
            Self::Class => K::Class,
            Self::ReadonlyArray => K::Array,
            Self::ReadonlyMap => K::Map,
            Self::ReadonlySet => K::Set,
        }
    }

    pub const fn started_counterpart(self) -> Option<Self> {
        match self {
            Self::Task => Some(Self::TaskHandle),
            Self::TaskHandle
            | Self::Array
            | Self::Map
            | Self::Set
            | Self::ReadonlyArray
            | Self::ReadonlyMap
            | Self::ReadonlySet
            | Self::Range
            | Self::Bytes
            | Self::GeneratorCursor
            | Self::AsyncGeneratorCursor
            | Self::Class => None,
        }
    }

    pub const fn mutable_counterpart(self) -> Option<Self> {
        match self {
            Self::ReadonlyArray => Some(Self::Array),
            Self::ReadonlyMap => Some(Self::Map),
            Self::ReadonlySet => Some(Self::Set),
            Self::Array
            | Self::Map
            | Self::Set
            | Self::Range
            | Self::Bytes
            | Self::Task
            | Self::TaskHandle
            | Self::GeneratorCursor
            | Self::AsyncGeneratorCursor
            | Self::Class => None,
        }
    }

    pub const fn is_readonly(self) -> bool {
        match self {
            Self::ReadonlyArray | Self::ReadonlyMap | Self::ReadonlySet => true,
            Self::Array
            | Self::Map
            | Self::Set
            | Self::Range
            | Self::Bytes
            | Self::Task
            | Self::TaskHandle
            | Self::GeneratorCursor
            | Self::AsyncGeneratorCursor
            | Self::Class => false,
        }
    }

    pub const fn unreadonly(self) -> Self {
        match self {
            Self::ReadonlyArray => Self::Array,
            Self::ReadonlyMap => Self::Map,
            Self::ReadonlySet => Self::Set,
            Self::Array
            | Self::Map
            | Self::Set
            | Self::Range
            | Self::Bytes
            | Self::Task
            | Self::TaskHandle
            | Self::GeneratorCursor
            | Self::AsyncGeneratorCursor
            | Self::Class => self,
        }
    }

    pub const fn readonly_counterpart(self) -> Option<Self> {
        match self {
            Self::Array => Some(Self::ReadonlyArray),
            Self::Map => Some(Self::ReadonlyMap),
            Self::Set => Some(Self::ReadonlySet),
            Self::ReadonlyArray | Self::ReadonlyMap | Self::ReadonlySet => Some(self),
            Self::Range
            | Self::Bytes
            | Self::Task
            | Self::TaskHandle
            | Self::GeneratorCursor
            | Self::AsyncGeneratorCursor
            | Self::Class => None,
        }
    }

    pub const fn is_array_family(self) -> bool {
        match self {
            Self::Array | Self::ReadonlyArray => true,
            Self::Map
            | Self::ReadonlyMap
            | Self::Set
            | Self::ReadonlySet
            | Self::Range
            | Self::Bytes
            | Self::Task
            | Self::TaskHandle
            | Self::GeneratorCursor
            | Self::AsyncGeneratorCursor
            | Self::Class => false,
        }
    }

    pub const fn is_map_family(self) -> bool {
        match self {
            Self::Map | Self::ReadonlyMap => true,
            Self::Array
            | Self::ReadonlyArray
            | Self::Set
            | Self::ReadonlySet
            | Self::Range
            | Self::Bytes
            | Self::Task
            | Self::TaskHandle
            | Self::GeneratorCursor
            | Self::AsyncGeneratorCursor
            | Self::Class => false,
        }
    }

    pub const fn is_set_family(self) -> bool {
        match self {
            Self::Set | Self::ReadonlySet => true,
            Self::Array
            | Self::ReadonlyArray
            | Self::Map
            | Self::ReadonlyMap
            | Self::Range
            | Self::Bytes
            | Self::Task
            | Self::TaskHandle
            | Self::GeneratorCursor
            | Self::AsyncGeneratorCursor
            | Self::Class => false,
        }
    }

    pub const fn core_module(self) -> &'static str {
        match self {
            Self::Array | Self::ReadonlyArray => "core:types/array",
            Self::Map | Self::ReadonlyMap => "core:types/map",
            Self::Set | Self::ReadonlySet => "core:types/set",
            Self::Range => "core:types/range",
            Self::Bytes => "core:types/bytes",
            Self::Class => "core:types/class",
            Self::Task | Self::TaskHandle | Self::GeneratorCursor | Self::AsyncGeneratorCursor => {
                "core:types/iteration"
            }
        }
    }
}

impl std::fmt::Display for BuiltinType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

crate::named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum EndpointType {
        Sender => "Sender",
        Receiver => "Receiver",
    }
}

impl EndpointType {
    pub const ORIGIN: &'static str = "runtime:task";

    pub fn identify(name: Atom, origin: Option<Atom>) -> Option<Self> {
        let origin = origin?;
        if origin != Atom::of_const(Self::ORIGIN) {
            return None;
        }
        Self::ALL
            .into_iter()
            .find(|e| Atom::of_const(e.name()) == name)
    }
}

crate::named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum CoreSequence {
        Generator => "Generator",
        AsyncGenerator => "AsyncGenerator",
    }
}

impl CoreSequence {
    pub const MODULE: &'static str = "core:types/generator";

    pub const fn for_async(is_async: bool) -> Self {
        if is_async {
            Self::AsyncGenerator
        } else {
            Self::Generator
        }
    }

    pub fn identify(name: Atom, origin: Option<Atom>) -> Option<Self> {
        if origin? != Atom::of_const(Self::MODULE) {
            return None;
        }
        Self::ALL
            .into_iter()
            .find(|s| Atom::of_const(s.name()) == name)
    }
}

crate::named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum CoreSum {
        Result => "Result",
        Step => "Step",
    }
}

impl CoreSum {
    pub const fn module(self) -> &'static str {
        match self {
            Self::Result => "core:types/result",
            Self::Step => "core:types/step",
        }
    }

    pub const fn failure_variant(self) -> &'static str {
        match self {
            Self::Result => "Err",
            Self::Step => "Done",
        }
    }

    pub const fn success_variant(self) -> &'static str {
        match self {
            Self::Result => "Ok",
            Self::Step => "Item",
        }
    }

    pub fn identify(name: Atom, origin: Option<Atom>) -> Option<Self> {
        let origin = origin?;
        Self::ALL
            .into_iter()
            .find(|s| Atom::of_const(s.name()) == name && Atom::of_const(s.module()) == origin)
    }

    pub fn named(name: Atom) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|s| Atom::of_const(s.name()) == name)
    }
}

crate::named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum LangConstraint {
        Hashable => "Hashable",
        Sendable => "Sendable",
    }
}

impl LangConstraint {
    pub const fn module(self) -> &'static str {
        match self {
            Self::Hashable => "core:types/hashable",
            Self::Sendable => "core:types/sendable",
        }
    }

    pub fn identify(name: Atom, origin: Option<Atom>) -> Option<Self> {
        let origin = origin?;
        Self::ALL
            .into_iter()
            .find(|c| Atom::of_const(c.name()) == name && Atom::of_const(c.module()) == origin)
    }
}

pub fn is_lang_type(name: Atom, origin: Option<Atom>) -> bool {
    LangPrimitive::identify(name, origin).is_some() || BuiltinType::identify(name, origin).is_some()
}
