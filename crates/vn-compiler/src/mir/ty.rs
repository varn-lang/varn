use vn_core::{FloatKind, IntKind, NumKind};
use vn_tir::{BackendTy, DynReason, EnumId, TyId, TyTable};
use vn_types::mir::{MirTy, RefShape};
use vn_types::register_meta::SlotKind;

pub(crate) fn mir_ty(
    ty: BackendTy,
    types: &TyTable,
    is_plain_enum: impl Fn(EnumId) -> bool + Copy,
) -> MirTy {
    let shaped = |shape| MirTy::Ref {
        shape,
        nullable: false,
    };
    let inner = |id: TyId| {
        types
            .contains(id)
            .then(|| mir_ty(types.get(id), types, is_plain_enum))
    };
    match ty {
        BackendTy::Unique(..) | BackendTy::Literal(_) => {
            widened(mir_ty(ty.representation(), types, is_plain_enum))
        }
        BackendTy::Enum(id, _) if is_plain_enum(id) => MirTy::Variant,
        BackendTy::Num(NumKind::Int(width)) => MirTy::Int(width),
        BackendTy::Num(NumKind::Float(width)) => MirTy::Float(width),
        BackendTy::Bool => MirTy::Bool,
        BackendTy::Char => MirTy::Char,
        BackendTy::Str => MirTy::Text { nullable: false },
        BackendTy::Class(..) => shaped(RefShape::Instance),
        BackendTy::Enum(..) => shaped(RefShape::EnumCell),
        BackendTy::Record(_) => shaped(RefShape::Record),
        BackendTy::Array(element) => shaped(RefShape::Array(
            inner(element).map_or(vn_core::ArrayStorage::Boxed, MirTy::element_storage),
        )),
        BackendTy::Tuple(_) => shaped(RefShape::Tuple),
        BackendTy::Map(..) => shaped(RefShape::Map),
        BackendTy::Set(_) => shaped(RefShape::Set),
        BackendTy::Range(_) => shaped(RefShape::Range),
        BackendTy::Bytes => shaped(RefShape::Bytes),
        BackendTy::Decimal => shaped(RefShape::Decimal),
        BackendTy::BigInt => shaped(RefShape::BigInt),
        BackendTy::Fn(_) => shaped(RefShape::Closure),
        BackendTy::Task(_) => shaped(RefShape::Task),
        BackendTy::TaskHandle(_) => shaped(RefShape::TaskHandle),
        BackendTy::GeneratorCursor(_) => shaped(RefShape::Generator),
        BackendTy::AsyncGeneratorCursor(_) => shaped(RefShape::AsyncGenerator),
        BackendTy::Dynamic(DynReason::Runtime) => shaped(RefShape::Runtime),
        BackendTy::Nullable(id) => inner(id).map_or(MirTy::Boxed, nullable),
        BackendTy::Void | BackendTy::Never | BackendTy::ClassObject(_) | BackendTy::Dynamic(_) => {
            MirTy::Boxed
        }
    }
}

fn widened(ty: MirTy) -> MirTy {
    match ty.slot_kind() {
        SlotKind::Int => MirTy::Int(IntKind::I64),
        SlotKind::Float => MirTy::Float(FloatKind::F64),
        SlotKind::U64
        | SlotKind::F32
        | SlotKind::Bool
        | SlotKind::Char
        | SlotKind::Variant
        | SlotKind::Str
        | SlotKind::Ref
        | SlotKind::Dynamic => ty,
    }
}

fn nullable(ty: MirTy) -> MirTy {
    match ty {
        MirTy::Text { .. } => MirTy::Text { nullable: true },
        MirTy::Ref { shape, .. } => MirTy::Ref {
            shape,
            nullable: true,
        },
        MirTy::Int(_)
        | MirTy::Float(_)
        | MirTy::Bool
        | MirTy::Char
        | MirTy::Variant
        | MirTy::View(_)
        | MirTy::Boxed => MirTy::Boxed,
    }
}
