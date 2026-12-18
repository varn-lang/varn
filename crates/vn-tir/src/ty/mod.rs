mod kinds;
mod params;
mod portable;
mod table;

pub use params::{ParamId, ParamOwner, TypeParamInfo};
pub use portable::PortableTable;
pub use table::TyTable;
use vn_core::TypeLiteral;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct TyId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct LiteralStrId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct TyListId(pub u32);

impl TyListId {
    pub const NONE: TyListId = TyListId(u32::MAX);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ShapeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct UnionId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeField {
    pub name: std::sync::Arc<str>,
    pub ty: BackendTy,
    pub optional: bool,
    pub readonly: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ClassId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct EnumId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct SigId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct FnId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ModuleId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct LocalId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum DynReason {
    HostBoundary,

    Union(UnionId),

    IndexSignature,

    Declared,

    CoreMember,

    Spread,

    Interface(ShapeId),

    Generic,

    Param(ParamId),
    Opaque,

    Boxed,

    Runtime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum BackendTy {
    Literal(TypeLiteral<LiteralStrId>),
    Num(vn_core::NumKind),
    Bool,
    Char,

    Str,
    Bytes,
    Decimal,
    BigInt,
    Array(TyId),
    Map(TyId, TyId),
    Set(TyId),
    Range(TyId),
    ClassObject(TyId),
    Generator(TyId),
    AsyncGenerator(TyId),
    Task(TyId),
    TaskHandle(TyId),
    Tuple(TyListId),
    Class(ClassId, TyListId),
    Record(ShapeId),
    Enum(EnumId, TyListId),
    Fn(SigId),

    Nullable(TyId),
    Void,
    Never,
    Dynamic(DynReason),
}
