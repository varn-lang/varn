use crate::node::TirExpr;
use crate::resolution::Resolution;
use crate::ty::{BackendTy, DynReason};
use crate::verify::VerifyError;
use crate::TirModule;
use vn_core::BinOp;

pub(super) fn check_binary(
    m: &TirModule,
    e: &TirExpr,
    op: BinOp,
    lhs: &TirExpr,
    rhs: &TirExpr,
    errors: &mut Vec<VerifyError>,
) {
    if op.is_comparison() {
        if e.ty != BackendTy::Bool {
            errors.push(VerifyError::new(
                format!("comparison {op:?} must produce Bool, node says {:?}", e.ty),
                e.span,
            ));
        }
        return;
    }

    if matches!(op, BinOp::In) {
        if e.ty != BackendTy::Bool {
            errors.push(VerifyError::new(
                format!("{op:?} must produce Bool, node says {:?}", e.ty),
                e.span,
            ));
        }
        return;
    }

    let l = lhs.ty.non_nullable(&m.types).representation();
    let r = rhs.ty.non_nullable(&m.types).representation();

    if matches!(l, BackendTy::Dynamic(_)) || matches!(r, BackendTy::Dynamic(_)) {
        return;
    }

    if l != r {
        errors.push(VerifyError::new(
            format!(
                "{op:?} mixes {:?} and {:?}; an explicit Cast is required",
                l, r
            ),
            e.span,
        ));
        return;
    }

    let expected = l;

    if e.ty != expected {
        errors.push(VerifyError::new(
            format!(
                "{op:?} on {:?} produces {:?}, node says {:?}",
                l, expected, e.ty
            ),
            e.span,
        ));
    }
}

pub(super) fn check_field(
    m: &TirModule,
    e: &TirExpr,
    object: &TirExpr,
    errors: &mut Vec<VerifyError>,
) {
    match &e.res {
        Resolution::FieldSlot(slot) => {
            let BackendTy::Class(c, _) = object.ty.non_nullable(&m.types) else {
                return;
            };
            let Some(field) = m.class(c).and_then(|ci| ci.field_at(*slot)) else {
                return;
            };

            if e.ty != field.ty
                && e.ty != field.ty.non_nullable(&m.types)
                && !matches!(field.ty, BackendTy::Dynamic(_))
            {
                errors.push(VerifyError::new(
                    format!(
                        "field `{}` is declared {:?}, node says {:?}",
                        field.name, field.ty, e.ty
                    ),
                    e.span,
                ));
            }
        }
        Resolution::RecordSlot(slot) => {
            if let BackendTy::Dynamic(DynReason::Union(union)) = object.ty.non_nullable(&m.types) {
                let holds = m.types.get_union(union).iter().all(|member| {
                    matches!(member.non_nullable(&m.types), BackendTy::Record(shape)
                        if usize::from(*slot) < m.types.get_shape(shape).len())
                });
                if !holds {
                    errors.push(VerifyError::new(
                        format!("record slot {slot} is out of range for a member of the union"),
                        e.span,
                    ));
                }
                return;
            }
            let BackendTy::Record(shape) = object.ty.non_nullable(&m.types) else {
                errors.push(VerifyError::new(
                    format!("record slot {slot} on a receiver that is not a record"),
                    e.span,
                ));
                return;
            };
            if usize::from(*slot) >= m.types.get_shape(shape).len() {
                errors.push(VerifyError::new(
                    format!("record slot {slot} is out of range"),
                    e.span,
                ));
            }
        }
        Resolution::StaticField(slot) => {
            let info = match object.ty.non_nullable(&m.types) {
                BackendTy::ClassObject(instance) => {
                    let held = m.types.get(instance);
                    if let BackendTy::Enum(id, _) = held {
                        m.enum_info(id).and_then(|ei| ei.static_at(*slot))
                    } else if let BackendTy::Class(c, _) = held {
                        m.class(c).and_then(|ci| ci.static_at(*slot))
                    } else {
                        errors.push(VerifyError::new(
                            format!("static field slot {slot} on a class object of no known class"),
                            e.span,
                        ));
                        return;
                    }
                }
                BackendTy::Enum(..)
                | BackendTy::Unique(..)
                | BackendTy::Literal(_)
                | BackendTy::Num(_)
                | BackendTy::Bool
                | BackendTy::Char
                | BackendTy::Str
                | BackendTy::Bytes
                | BackendTy::Decimal
                | BackendTy::BigInt
                | BackendTy::Array(..)
                | BackendTy::Map(..)
                | BackendTy::Set(_)
                | BackendTy::Range(_)
                | BackendTy::Task(_)
                | BackendTy::GeneratorCursor(_)
                | BackendTy::AsyncGeneratorCursor(_)
                | BackendTy::TaskHandle(_)
                | BackendTy::Tuple(_)
                | BackendTy::Class(..)
                | BackendTy::Record(_)
                | BackendTy::Fn(_)
                | BackendTy::Nullable(_)
                | BackendTy::Void
                | BackendTy::Never
                | BackendTy::Dynamic(_) => {
                    errors.push(VerifyError::new(
                        format!(
                            "static field slot {slot} on a receiver that is not a class object"
                        ),
                        e.span,
                    ));
                    return;
                }
            };
            let Some(info) = info else {
                errors.push(VerifyError::new(
                    format!("static field slot {slot} is out of range"),
                    e.span,
                ));
                return;
            };

            if e.ty != info.ty && e.ty != info.ty.non_nullable(&m.types) {
                errors.push(VerifyError::new(
                    format!(
                        "static `{}` is declared {:?}, node says {:?}",
                        info.name, info.ty, e.ty
                    ),
                    e.span,
                ));
            }
        }
        Resolution::None
        | Resolution::Local(_)
        | Resolution::Param(_)
        | Resolution::Upvalue(_)
        | Resolution::GlobalSlot(_)
        | Resolution::NativeGlobal(_)
        | Resolution::ModuleSlot { .. }
        | Resolution::InterfaceMember(_)
        | Resolution::VtableSlot(_)
        | Resolution::DirectFn(_)
        | Resolution::Intrinsic(_)
        | Resolution::NativeOp(_)
        | Resolution::NativeDecode { .. }
        | Resolution::EnumVariant { .. }
        | Resolution::ByName { .. } => {}
    }
}

pub(super) fn check_index(
    m: &TirModule,
    e: &TirExpr,
    object: &TirExpr,
    errors: &mut Vec<VerifyError>,
) {
    if let BackendTy::Array(el, _) = object.ty.non_nullable(&m.types) {
        let elem = m.types.get(el);
        if e.ty != elem {
            errors.push(VerifyError::new(
                format!(
                    "indexing an array of {:?} must produce {:?}, node says {:?}",
                    elem, elem, e.ty
                ),
                e.span,
            ));
        }
    }
}

pub(super) fn check_variant_payload(
    m: &TirModule,
    e: &TirExpr,
    value: &TirExpr,
    tag: i64,
    field: u16,
    errors: &mut Vec<VerifyError>,
) {
    let BackendTy::Enum(id, _) = value.ty.non_nullable(&m.types) else {
        return;
    };
    let Some(info) = m.enum_info(id) else {
        return;
    };
    let Some(variant) = info.variant_at(tag) else {
        errors.push(VerifyError::new(
            format!(
                "VariantPayload names tag {tag}, which EnumId({}) has no variant for",
                id.0
            ),
            e.span,
        ));
        return;
    };
    let Some(&field_ty) = (field as usize)
        .checked_sub(info.fields.len())
        .and_then(|payload| variant.payload.get(payload))
    else {
        errors.push(VerifyError::new(
            format!(
                "VariantPayload field {field} is out of range for variant `{}`",
                variant.name
            ),
            e.span,
        ));
        return;
    };
    if e.ty != field_ty {
        errors.push(VerifyError::new(
            format!(
                "variant `{}` field {field} is {:?}, node says {:?}",
                variant.name, field_ty, e.ty
            ),
            e.span,
        ));
    }
}
