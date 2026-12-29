use super::super::ir::SsaFunc;
use vn_tir::{BackendTy, DynReason};

pub(super) fn derive_register_meta(
    ssa: &SsaFunc,
    reg: &[u8],
    register_count: u16,
    window_start: u8,
    param_kinds: &[vn_types::register_meta::SlotKind],
) -> Vec<vn_types::register_meta::RegisterMeta> {
    use vn_types::register_meta::{RegisterMeta, SlotKind};
    let n = register_count as usize;
    let mut kinds: Vec<Option<SlotKind>> = vec![None; n];

    if n > 0 {
        kinds[0] = Some(SlotKind::Dynamic);
    }
    for (i, pk) in param_kinds.iter().enumerate() {
        if 1 + i < n {
            kinds[1 + i] = Some(*pk);
        }
    }
    for (vi, def) in ssa.values.iter().enumerate() {
        let Some(&r) = reg.get(vi) else { continue };
        let r = r as usize;
        if r >= n || r >= window_start as usize {
            continue;
        }
        let k = ssa.slot_of_ty(def.ty);
        kinds[r] = Some(match kinds[r] {
            None => k,
            Some(cur) if cur == k => cur,
            Some(_) => SlotKind::Dynamic,
        });
    }
    kinds
        .into_iter()
        .map(|k| RegisterMeta {
            kind: k.unwrap_or(SlotKind::Dynamic),
        })
        .collect()
}

pub(crate) fn slot_kind_of(
    ty: BackendTy,
    is_plain_enum: impl Fn(vn_tir::EnumId) -> bool + Copy,
) -> vn_types::register_meta::SlotKind {
    use vn_types::register_meta::SlotKind;
    match ty {
        BackendTy::Unique(..) | BackendTy::Literal(_) => {
            slot_kind_of(ty.representation(), is_plain_enum)
        }
        BackendTy::Enum(id, _) if is_plain_enum(id) => SlotKind::Variant,
        BackendTy::Num(vn_core::NumKind::Int(vn_core::IntKind::U64)) => SlotKind::U64,
        BackendTy::Num(vn_core::NumKind::Int(_)) => SlotKind::Int,
        BackendTy::Num(vn_core::NumKind::Float(vn_core::FloatKind::F32)) => SlotKind::F32,
        BackendTy::Num(vn_core::NumKind::Float(_)) => SlotKind::Float,
        BackendTy::Bool => SlotKind::Bool,
        BackendTy::Char => SlotKind::Char,
        BackendTy::Str => SlotKind::Str,

        BackendTy::Class(..)
        | BackendTy::Enum(..)
        | BackendTy::Array(..)
        | BackendTy::Bytes
        | BackendTy::Record(_)
        | BackendTy::Fn(_)
        | BackendTy::Map(..)
        | BackendTy::Set(_)
        | BackendTy::Tuple(_)
        | BackendTy::Decimal
        | BackendTy::BigInt
        | BackendTy::Dynamic(DynReason::Runtime)
        | BackendTy::Range(_)
        | BackendTy::Task(_)
        | BackendTy::GeneratorCursor(_)
        | BackendTy::AsyncGeneratorCursor(_)
        | BackendTy::TaskHandle(_) => SlotKind::Ref,

        BackendTy::Nullable(_)
        | BackendTy::Void
        | BackendTy::Never
        | BackendTy::ClassObject(_)
        | BackendTy::Dynamic(_) => SlotKind::Dynamic,
    }
}
