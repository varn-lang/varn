use vn_core::{ArrayStorage, FloatKind, IntKind, NumKind};
use vn_tir::{BackendTy, DynReason, Elements, EnumId, TyId, TyTable};
use vn_types::mir::{HeldElements, MirTy, RefShape};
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
        BackendTy::Array(element, elements) => {
            let held = types.contains(element).then(|| types.get(element));
            let storage = if held.is_some_and(|ty| is_a_union_of_cells(ty, types, is_plain_enum)) {
                ArrayStorage::Ref
            } else {
                inner(element).map_or(ArrayStorage::Boxed, MirTy::element_storage)
            };
            let settled = storage != ArrayStorage::Boxed
                || held.is_some_and(|ty| is_always_boxed(ty, elements, types));
            shaped(RefShape::Array(HeldElements { storage, settled }))
        }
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

fn is_always_boxed(ty: BackendTy, elements: Elements, types: &TyTable) -> bool {
    match ty {
        BackendTy::Str | BackendTy::Enum(..) => true,
        BackendTy::Unique(..) | BackendTy::Literal(_) => {
            is_always_boxed(ty.representation(), elements, types)
        }
        BackendTy::Nullable(inner) => {
            elements == Elements::Exact
                || types.contains(inner) && types.get(inner).representation() == BackendTy::Str
        }
        BackendTy::Dynamic(DynReason::Interface(_)) => elements == Elements::Exact,
        BackendTy::Dynamic(DynReason::Union(id)) => {
            elements == Elements::Exact
                && types.contains_union(id)
                && types.get_union(id).iter().all(|member| {
                    !matches!(member, BackendTy::Dynamic(_))
                        || matches!(member, BackendTy::Dynamic(DynReason::Interface(_)))
                })
        }
        BackendTy::Num(_)
        | BackendTy::Bool
        | BackendTy::Char
        | BackendTy::Bytes
        | BackendTy::Decimal
        | BackendTy::BigInt
        | BackendTy::Array(..)
        | BackendTy::Map(..)
        | BackendTy::Set(_)
        | BackendTy::Range(_)
        | BackendTy::ClassObject(_)
        | BackendTy::GeneratorCursor(_)
        | BackendTy::AsyncGeneratorCursor(_)
        | BackendTy::Task(_)
        | BackendTy::TaskHandle(_)
        | BackendTy::Tuple(_)
        | BackendTy::Class(..)
        | BackendTy::Record(_)
        | BackendTy::Fn(_)
        | BackendTy::Void
        | BackendTy::Never
        | BackendTy::Dynamic(_) => false,
    }
}

fn is_a_union_of_cells(
    ty: BackendTy,
    types: &TyTable,
    is_plain_enum: impl Fn(EnumId) -> bool + Copy,
) -> bool {
    let BackendTy::Dynamic(DynReason::Union(id)) = ty else {
        return false;
    };
    types.contains_union(id)
        && !types.get_union(id).is_empty()
        && types
            .get_union(id)
            .iter()
            .all(|member| is_cell(*member, is_plain_enum))
}

fn is_cell(ty: BackendTy, is_plain_enum: impl Fn(EnumId) -> bool + Copy) -> bool {
    match ty {
        BackendTy::Enum(id, _) => !is_plain_enum(id),
        BackendTy::Unique(..) => is_cell(ty.representation(), is_plain_enum),
        BackendTy::Class(..)
        | BackendTy::Record(_)
        | BackendTy::Array(..)
        | BackendTy::Tuple(_)
        | BackendTy::Map(..)
        | BackendTy::Set(_)
        | BackendTy::Range(_)
        | BackendTy::Bytes
        | BackendTy::Decimal
        | BackendTy::BigInt
        | BackendTy::Fn(_)
        | BackendTy::Task(_)
        | BackendTy::TaskHandle(_)
        | BackendTy::GeneratorCursor(_)
        | BackendTy::AsyncGeneratorCursor(_) => true,
        BackendTy::Num(_)
        | BackendTy::Bool
        | BackendTy::Char
        | BackendTy::Str
        | BackendTy::Literal(_)
        | BackendTy::Nullable(_)
        | BackendTy::Void
        | BackendTy::Never
        | BackendTy::ClassObject(_)
        | BackendTy::Dynamic(_) => false,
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
        MirTy::Int(_) | MirTy::Float(_) | MirTy::Bool | MirTy::Char | MirTy::Variant => {
            MirTy::Optional(ty.slot_kind())
        }
        MirTy::Optional(_) => ty,
        MirTy::View(_) | MirTy::Boxed => MirTy::Boxed,
    }
}
