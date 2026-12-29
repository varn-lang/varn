use serde::{Deserialize, Serialize};
use vn_core::{ArrayStorage, FloatKind, IntKind, NumKind};

use crate::register_meta::SlotKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MirTy {
    Int(IntKind),
    Float(FloatKind),
    Bool,
    Char,
    Variant,
    Text { nullable: bool },
    Ref { shape: RefShape, nullable: bool },
    Optional(SlotKind),
    Boxed,
    View(super::ViewKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldElements {
    pub storage: ArrayStorage,
    pub settled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefShape {
    Instance,
    EnumCell,
    Record,
    Array(HeldElements),
    Tuple,
    Map,
    Set,
    Range,
    Bytes,
    Decimal,
    BigInt,
    Closure,
    Task,
    TaskHandle,
    Generator,
    AsyncGenerator,
    Runtime,
}

impl MirTy {
    pub fn slot_kind(self) -> SlotKind {
        match self {
            MirTy::Int(IntKind::U64) => SlotKind::U64,
            MirTy::Int(_) => SlotKind::Int,
            MirTy::Float(FloatKind::F32) => SlotKind::F32,
            MirTy::Float(FloatKind::F64) => SlotKind::Float,
            MirTy::Bool => SlotKind::Bool,
            MirTy::View(_) => SlotKind::Int,
            MirTy::Char => SlotKind::Char,
            MirTy::Variant => SlotKind::Variant,
            MirTy::Text { nullable: false } => SlotKind::Str,
            MirTy::Ref {
                nullable: false, ..
            } => SlotKind::Ref,
            MirTy::Text { nullable: true }
            | MirTy::Ref { nullable: true, .. }
            | MirTy::Optional(_)
            | MirTy::Boxed => SlotKind::Dynamic,
        }
    }

    pub fn element_storage(self) -> ArrayStorage {
        let narrow = match self {
            MirTy::Int(width) => Some(ArrayStorage::of_num(NumKind::Int(width))),
            MirTy::Float(width) => Some(ArrayStorage::of_num(NumKind::Float(width))),
            MirTy::Bool
            | MirTy::Char
            | MirTy::Variant
            | MirTy::Text { .. }
            | MirTy::Ref { .. }
            | MirTy::View(_)
            | MirTy::Optional(_)
            | MirTy::Boxed => None,
        };
        narrow
            .filter(|storage| storage.is_narrow())
            .unwrap_or_else(|| self.slot_kind().array_storage())
    }
}
