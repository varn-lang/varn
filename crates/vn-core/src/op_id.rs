use crate::runtime_kind::RuntimeKind;

pub const CORE_MODULE: &str = "globals";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnownOp {
    ArrayPush,
    IntToString,
    StrStartsWith,
    StrEndsWith,
    StrSlice,
    StrIndexOf,
    StrIncludes,
    StrSplit,
    StrSubstring,
    StrCharCodeAt,
    GeneratorResume,
    ArrayNew,
    MapNew,
    SetNew,
    ArrayMap,
    ArrayFilter,
    ArrayReduce,
    ArrayForEach,
    ArrayEvery,
    ArraySome,
    ArrayFind,
    ArrayFindIndex,
    ArrayReserve,
    ArraySort,
    ArrayToSorted,
    ArraySlice,
    MapForEach,
    MapKeys,
    MapValues,
    SetForEach,
    SetValues,
    MapGet,
    MapHas,
    MapSize,
    SetHas,
    SetSize,
    MapSet,
    SetAdd,
    ArrayIncludes,
    ArrayIndexOf,
    ArrayPop,
}

impl KnownOp {
    pub const ALL: [KnownOp; 41] = [
        KnownOp::ArrayPush,
        KnownOp::IntToString,
        KnownOp::StrStartsWith,
        KnownOp::StrEndsWith,
        KnownOp::StrSlice,
        KnownOp::StrIndexOf,
        KnownOp::StrIncludes,
        KnownOp::StrSplit,
        KnownOp::StrSubstring,
        KnownOp::StrCharCodeAt,
        KnownOp::GeneratorResume,
        KnownOp::ArrayNew,
        KnownOp::MapNew,
        KnownOp::SetNew,
        KnownOp::ArrayMap,
        KnownOp::ArrayFilter,
        KnownOp::ArrayReduce,
        KnownOp::ArrayForEach,
        KnownOp::ArrayEvery,
        KnownOp::ArraySome,
        KnownOp::ArrayFind,
        KnownOp::ArrayFindIndex,
        KnownOp::ArrayReserve,
        KnownOp::ArraySort,
        KnownOp::ArrayToSorted,
        KnownOp::ArraySlice,
        KnownOp::MapForEach,
        KnownOp::MapKeys,
        KnownOp::MapValues,
        KnownOp::SetForEach,
        KnownOp::SetValues,
        KnownOp::MapGet,
        KnownOp::MapHas,
        KnownOp::MapSize,
        KnownOp::SetHas,
        KnownOp::SetSize,
        KnownOp::MapSet,
        KnownOp::SetAdd,
        KnownOp::ArrayIncludes,
        KnownOp::ArrayIndexOf,
        KnownOp::ArrayPop,
    ];

    pub const fn id(self) -> u64 {
        crate::runtime_ops::RuntimeOp::COUNT as u64 + self as u64
    }

    pub fn names(self) -> (RuntimeKind, &'static str) {
        match self {
            KnownOp::ArrayPush => (RuntimeKind::Array, crate::MemberKey::Push.name()),
            KnownOp::IntToString => (RuntimeKind::Int, crate::MemberKey::ToString.name()),
            KnownOp::StrStartsWith => (RuntimeKind::Str, crate::MemberKey::StartsWith.name()),
            KnownOp::StrEndsWith => (RuntimeKind::Str, crate::MemberKey::EndsWith.name()),
            KnownOp::StrSlice => (RuntimeKind::Str, crate::MemberKey::Slice.name()),
            KnownOp::StrIndexOf => (RuntimeKind::Str, crate::MemberKey::IndexOf.name()),
            KnownOp::StrIncludes => (RuntimeKind::Str, crate::MemberKey::Includes.name()),
            KnownOp::StrSplit => (RuntimeKind::Str, crate::MemberKey::Split.name()),
            KnownOp::StrSubstring => (RuntimeKind::Str, crate::MemberKey::Substring.name()),
            KnownOp::StrCharCodeAt => (RuntimeKind::Str, crate::MemberKey::CharCodeAt.name()),
            KnownOp::GeneratorResume => (
                RuntimeKind::GeneratorCursor,
                crate::MemberKey::GeneratorResume.name(),
            ),
            KnownOp::ArrayNew => (RuntimeKind::Array, crate::TokenKind::Constructor.as_str()),
            KnownOp::MapNew => (RuntimeKind::Map, crate::TokenKind::Constructor.as_str()),
            KnownOp::SetNew => (RuntimeKind::Set, crate::TokenKind::Constructor.as_str()),
            KnownOp::ArrayMap => (RuntimeKind::Array, crate::MemberKey::Map.name()),
            KnownOp::ArrayFilter => (RuntimeKind::Array, crate::MemberKey::Filter.name()),
            KnownOp::ArrayReduce => (RuntimeKind::Array, crate::MemberKey::Reduce.name()),
            KnownOp::ArrayForEach => (RuntimeKind::Array, crate::MemberKey::ForEach.name()),
            KnownOp::ArrayEvery => (RuntimeKind::Array, crate::MemberKey::Every.name()),
            KnownOp::ArraySome => (RuntimeKind::Array, crate::MemberKey::Some.name()),
            KnownOp::ArrayFind => (RuntimeKind::Array, crate::MemberKey::Find.name()),
            KnownOp::ArrayFindIndex => (RuntimeKind::Array, crate::MemberKey::FindIndex.name()),
            KnownOp::ArrayReserve => (RuntimeKind::Array, crate::MemberKey::Reserve.name()),
            KnownOp::ArraySort => (RuntimeKind::Array, crate::MemberKey::Sort.name()),
            KnownOp::ArrayToSorted => (RuntimeKind::Array, crate::MemberKey::ToSorted.name()),
            KnownOp::ArraySlice => (RuntimeKind::Array, crate::MemberKey::Slice.name()),
            KnownOp::MapForEach => (RuntimeKind::Map, crate::MemberKey::ForEach.name()),
            KnownOp::MapKeys => (RuntimeKind::Map, crate::MemberKey::Keys.name()),
            KnownOp::MapValues => (RuntimeKind::Map, crate::MemberKey::Values.name()),
            KnownOp::SetForEach => (RuntimeKind::Set, crate::MemberKey::ForEach.name()),
            KnownOp::SetValues => (RuntimeKind::Set, crate::MemberKey::Values.name()),
            KnownOp::MapGet => (RuntimeKind::Map, crate::MemberKey::Get.name()),
            KnownOp::MapHas => (RuntimeKind::Map, crate::MemberKey::Has.name()),
            KnownOp::MapSize => (RuntimeKind::Map, crate::MemberKey::Size.name()),
            KnownOp::SetHas => (RuntimeKind::Set, crate::MemberKey::Has.name()),
            KnownOp::SetSize => (RuntimeKind::Set, crate::MemberKey::Size.name()),
            KnownOp::MapSet => (RuntimeKind::Map, crate::MemberKey::Set.name()),
            KnownOp::SetAdd => (RuntimeKind::Set, crate::MemberKey::Add.name()),
            KnownOp::ArrayIncludes => (RuntimeKind::Array, crate::MemberKey::Includes.name()),
            KnownOp::ArrayIndexOf => (RuntimeKind::Array, crate::MemberKey::IndexOf.name()),
            KnownOp::ArrayPop => (RuntimeKind::Array, crate::MemberKey::Pop.name()),
        }
    }

    pub const fn calls_back(self) -> bool {
        match self {
            KnownOp::ArrayPush
            | KnownOp::IntToString
            | KnownOp::StrStartsWith
            | KnownOp::StrEndsWith
            | KnownOp::StrSlice
            | KnownOp::StrIndexOf
            | KnownOp::StrIncludes
            | KnownOp::StrSplit
            | KnownOp::StrSubstring
            | KnownOp::StrCharCodeAt
            | KnownOp::ArrayReserve
            | KnownOp::ArraySlice
            | KnownOp::MapKeys
            | KnownOp::MapValues
            | KnownOp::SetValues
            | KnownOp::MapGet
            | KnownOp::MapHas
            | KnownOp::MapSize
            | KnownOp::SetHas
            | KnownOp::SetSize
            | KnownOp::MapSet
            | KnownOp::SetAdd
            | KnownOp::ArrayIncludes
            | KnownOp::ArrayIndexOf
            | KnownOp::ArrayPop => false,
            KnownOp::GeneratorResume
            | KnownOp::ArrayNew
            | KnownOp::MapNew
            | KnownOp::SetNew
            | KnownOp::ArrayMap
            | KnownOp::ArrayFilter
            | KnownOp::ArrayReduce
            | KnownOp::ArrayForEach
            | KnownOp::ArrayEvery
            | KnownOp::ArraySome
            | KnownOp::ArrayFind
            | KnownOp::ArrayFindIndex
            | KnownOp::ArraySort
            | KnownOp::ArrayToSorted
            | KnownOp::MapForEach
            | KnownOp::SetForEach => true,
        }
    }

    pub const fn only_reads(self) -> bool {
        match self {
            KnownOp::StrStartsWith
            | KnownOp::StrEndsWith
            | KnownOp::StrIndexOf
            | KnownOp::StrIncludes
            | KnownOp::MapGet
            | KnownOp::MapHas
            | KnownOp::MapSize
            | KnownOp::SetHas
            | KnownOp::SetSize
            | KnownOp::ArrayIncludes
            | KnownOp::ArrayIndexOf => true,
            KnownOp::ArrayPush
            | KnownOp::IntToString
            | KnownOp::StrSlice
            | KnownOp::StrSplit
            | KnownOp::StrSubstring
            | KnownOp::StrCharCodeAt
            | KnownOp::GeneratorResume
            | KnownOp::ArrayNew
            | KnownOp::MapNew
            | KnownOp::SetNew
            | KnownOp::ArrayMap
            | KnownOp::ArrayFilter
            | KnownOp::ArrayReduce
            | KnownOp::ArrayForEach
            | KnownOp::ArrayEvery
            | KnownOp::ArraySome
            | KnownOp::ArrayFind
            | KnownOp::ArrayFindIndex
            | KnownOp::ArrayReserve
            | KnownOp::ArraySort
            | KnownOp::ArrayToSorted
            | KnownOp::ArraySlice
            | KnownOp::MapForEach
            | KnownOp::MapKeys
            | KnownOp::MapValues
            | KnownOp::SetForEach
            | KnownOp::SetValues
            | KnownOp::MapSet
            | KnownOp::SetAdd
            | KnownOp::ArrayPop => false,
        }
    }

    pub fn of_id(id: u64) -> Option<KnownOp> {
        KnownOp::ALL.into_iter().find(|op| op.id() == id)
    }

    pub fn from_names(class: &str, method: &str) -> Option<KnownOp> {
        KnownOp::ALL.into_iter().find(|op| {
            let (kind, name) = op.names();
            kind.name() == class && name == method
        })
    }
}

pub const FIRST_REGISTRY_ID: u64 =
    crate::runtime_ops::RuntimeOp::COUNT as u64 + KnownOp::ALL.len() as u64;

pub const CORE_CLASSES: [RuntimeKind; 14] = [
    RuntimeKind::Array,
    RuntimeKind::Str,
    RuntimeKind::Bytes,
    RuntimeKind::Map,
    RuntimeKind::Set,
    RuntimeKind::Range,
    RuntimeKind::GeneratorCursor,
    RuntimeKind::AsyncGeneratorCursor,
    RuntimeKind::Int,
    RuntimeKind::Float,
    RuntimeKind::Bool,
    RuntimeKind::Char,
    RuntimeKind::Decimal,
    RuntimeKind::BigInt,
];

#[inline]
pub fn is_core_class(tag: RuntimeKind) -> bool {
    CORE_CLASSES.contains(&tag)
}

pub fn core_class_names() -> impl Iterator<Item = &'static str> {
    CORE_CLASSES.into_iter().filter_map(core_class_name).chain(
        crate::NumKind::ALL
            .into_iter()
            .filter(|kind| !kind.is_default_width())
            .map(crate::NumKind::name),
    )
}

pub fn core_class_name(tag: RuntimeKind) -> Option<&'static str> {
    is_core_class(tag).then(|| tag.name())
}
