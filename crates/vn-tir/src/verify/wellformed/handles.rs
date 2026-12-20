use super::super::VerifyError;
use crate::node::{TirExpr, TirExprKind};
use crate::resolution::Resolution;
use crate::ty::{BackendTy, DynReason, TyId, TyListId};
use crate::{TirFunction, TirModule};
use rustc_hash::FxHashSet as HashSet;

pub(super) fn check_ty(m: &TirModule, ty: BackendTy, e: &TirExpr, errors: &mut Vec<VerifyError>) {
    let mut visited = HashSet::default();
    let mut pending = vec![ty];
    while let Some(ty) = pending.pop() {
        if !visited.insert(ty) {
            continue;
        }
        for missing in missing_handles(m, ty) {
            errors.push(VerifyError::new(
                format!("type names {missing}, which has no entry"),
                e.span,
            ));
        }
        m.types.for_each_child(ty, &mut |child| pending.push(child));
    }
}

fn missing_handles(m: &TirModule, ty: BackendTy) -> Vec<String> {
    let entry = |id: TyId| (!m.types.contains(id)).then(|| format!("TyId({})", id.0));
    let list = |id: TyListId| (!m.types.contains_list(id)).then(|| format!("TyListId({})", id.0));
    let missing = match ty {
        BackendTy::Unique(id, _) => [
            m.types
                .unique_name(id)
                .is_none()
                .then(|| format!("UniqueId({})", id.0)),
            None,
        ],
        BackendTy::Literal(vn_core::TypeLiteral::Str(id)) => [
            m.types
                .literal_str(id)
                .is_none()
                .then(|| format!("LiteralStrId({})", id.0)),
            None,
        ],
        BackendTy::Record(shape) => [
            (!m.types.contains_shape(shape)).then(|| format!("ShapeId({})", shape.0)),
            None,
        ],
        BackendTy::Class(class, args) => [
            m.class(class)
                .is_none()
                .then(|| format!("ClassId({})", class.0)),
            list(args),
        ],
        BackendTy::Enum(id, args) => [
            m.enum_info(id)
                .is_none()
                .then(|| format!("EnumId({})", id.0)),
            list(args),
        ],
        BackendTy::Fn(signature) => [
            m.signature(signature)
                .is_none()
                .then(|| format!("SigId({})", signature.0)),
            None,
        ],
        BackendTy::Array(inner)
        | BackendTy::Set(inner)
        | BackendTy::Range(inner)
        | BackendTy::Task(inner)
        | BackendTy::Generator(inner)
        | BackendTy::AsyncGenerator(inner)
        | BackendTy::ClassObject(inner)
        | BackendTy::TaskHandle(inner)
        | BackendTy::Nullable(inner) => [entry(inner), None],
        BackendTy::Map(key, value) => [entry(key), entry(value)],
        BackendTy::Tuple(items) => [list(items), None],
        BackendTy::Literal(
            vn_core::TypeLiteral::Int(_)
            | vn_core::TypeLiteral::Bool(_)
            | vn_core::TypeLiteral::Char(_),
        )
        | BackendTy::Num(_)
        | BackendTy::Bool
        | BackendTy::Char
        | BackendTy::Str
        | BackendTy::Bytes
        | BackendTy::Decimal
        | BackendTy::BigInt
        | BackendTy::Void
        | BackendTy::Never
        | BackendTy::Dynamic(_) => [None, None],
    };
    missing.into_iter().flatten().collect()
}

pub(super) fn check_res(
    m: &TirModule,
    f: &TirFunction,
    e: &TirExpr,
    errors: &mut Vec<VerifyError>,
) {
    let receiver_class = |recv: &TirExpr| match recv.ty.non_nullable(&m.types) {
        BackendTy::Class(c, _) => Some(c),
        BackendTy::Unique(..)
        | BackendTy::Literal(_)
        | BackendTy::Num(_)
        | BackendTy::Bool
        | BackendTy::Char
        | BackendTy::Str
        | BackendTy::Bytes
        | BackendTy::Decimal
        | BackendTy::BigInt
        | BackendTy::Array(_)
        | BackendTy::Map(..)
        | BackendTy::Set(_)
        | BackendTy::Range(_)
        | BackendTy::Task(_)
        | BackendTy::Generator(_)
        | BackendTy::AsyncGenerator(_)
        | BackendTy::ClassObject(_)
        | BackendTy::TaskHandle(_)
        | BackendTy::Tuple(_)
        | BackendTy::Enum(..)
        | BackendTy::Fn(_)
        | BackendTy::Nullable(_)
        | BackendTy::Void
        | BackendTy::Never
        | BackendTy::Record(_)
        | BackendTy::Dynamic(_) => None,
    };

    match &e.res {
        Resolution::FieldSlot(slot) => {
            if let TirExprKind::Field { object, .. } = &e.kind {
                match receiver_class(object) {
                    Some(c) => {
                        let ok = m.class(c).and_then(|ci| ci.field_at(*slot)).is_some();
                        if !ok {
                            errors.push(VerifyError::new(
                                format!(
                                    "field slot {slot} is out of range for class ClassId({})",
                                    c.0
                                ),
                                e.span,
                            ));
                        }
                    }
                    None => {
                        let ok = match object.ty.non_nullable(&m.types) {
                            BackendTy::Enum(en, _) => m
                                .enum_info(en)
                                .is_some_and(|info| (*slot as usize) < info.fields.len()),
                            BackendTy::Dynamic(DynReason::Param(param)) => {
                                matches!(m.types.param_bound(param).map(|b| b.non_nullable(&m.types)),
                                    Some(BackendTy::Class(c, _))
                                        if m.class(c).and_then(|ci| ci.field_at(*slot)).is_some())
                            }
                            BackendTy::Dynamic(DynReason::Union(union)) => {
                                m.types.get_union(union).iter().all(|member| {
                                    matches!(member.non_nullable(&m.types), BackendTy::Class(c, _)
                                        if m.class(c).and_then(|ci| ci.field_at(*slot)).is_some())
                                })
                            }
                            BackendTy::Unique(..)
                            | BackendTy::Literal(_)
                            | BackendTy::Num(_)
                            | BackendTy::Bool
                            | BackendTy::Char
                            | BackendTy::Str
                            | BackendTy::Bytes
                            | BackendTy::Decimal
                            | BackendTy::BigInt
                            | BackendTy::Array(_)
                            | BackendTy::Map(..)
                            | BackendTy::Set(_)
                            | BackendTy::Range(_)
                            | BackendTy::Task(_)
                            | BackendTy::Generator(_)
                            | BackendTy::AsyncGenerator(_)
                            | BackendTy::ClassObject(_)
                            | BackendTy::TaskHandle(_)
                            | BackendTy::Tuple(_)
                            | BackendTy::Class(..)
                            | BackendTy::Fn(_)
                            | BackendTy::Nullable(_)
                            | BackendTy::Void
                            | BackendTy::Never
                            | BackendTy::Record(_)
                            | BackendTy::Dynamic(_) => false,
                        };
                        if !ok {
                            errors.push(VerifyError::new(
                                format!(
                                    "field slot {slot} on a receiver that is neither a class nor an enum with that field"
                                ),
                                e.span,
                            ));
                        }
                    }
                }
            }
        }
        Resolution::VtableSlot(slot) => {
            if let TirExprKind::MethodCall { recv, .. } = &e.kind {
                match receiver_class(recv) {
                    Some(c) => {
                        let ok = m.class(c).and_then(|ci| ci.method_at(*slot)).is_some();
                        if !ok {
                            errors.push(VerifyError::new(
                                format!(
                                    "vtable slot {slot} is out of range for class ClassId({})",
                                    c.0
                                ),
                                e.span,
                            ));
                        }
                    }
                    None => {
                        let ok = match recv.ty.non_nullable(&m.types) {
                            BackendTy::Enum(en, _) => m
                                .enum_info(en)
                                .and_then(|info| info.member_at(*slot))
                                .is_some(),
                            BackendTy::Dynamic(DynReason::Param(param)) => {
                                matches!(m.types.param_bound(param).map(|b| b.non_nullable(&m.types)),
                                    Some(BackendTy::Class(c, _))
                                        if m.class(c).and_then(|ci| ci.method_at(*slot)).is_some())
                            }
                            BackendTy::Dynamic(DynReason::Union(union)) => {
                                m.types.get_union(union).iter().all(|member| {
                                    matches!(member.non_nullable(&m.types), BackendTy::Class(c, _)
                                        if m.class(c).and_then(|ci| ci.method_at(*slot)).is_some())
                                })
                            }
                            BackendTy::Unique(..)
                            | BackendTy::Literal(_)
                            | BackendTy::Num(_)
                            | BackendTy::Bool
                            | BackendTy::Char
                            | BackendTy::Str
                            | BackendTy::Bytes
                            | BackendTy::Decimal
                            | BackendTy::BigInt
                            | BackendTy::Array(_)
                            | BackendTy::Map(..)
                            | BackendTy::Set(_)
                            | BackendTy::Range(_)
                            | BackendTy::Task(_)
                            | BackendTy::Generator(_)
                            | BackendTy::AsyncGenerator(_)
                            | BackendTy::ClassObject(_)
                            | BackendTy::TaskHandle(_)
                            | BackendTy::Tuple(_)
                            | BackendTy::Class(..)
                            | BackendTy::Fn(_)
                            | BackendTy::Nullable(_)
                            | BackendTy::Void
                            | BackendTy::Never
                            | BackendTy::Record(_)
                            | BackendTy::Dynamic(_) => false,
                        };
                        if !ok {
                            errors.push(VerifyError::new(
                                format!(
                                    "vtable slot {slot} on a receiver that is not a class or enum with that member"
                                ),
                                e.span,
                            ));
                        }
                    }
                }
            }
        }
        Resolution::GlobalSlot(slot) => {
            if *slot as usize >= m.globals.len() {
                errors.push(VerifyError::new(
                    format!("global slot {slot} is out of range"),
                    e.span,
                ));
            }
        }
        Resolution::DirectFn(f_id) => {
            if m.function(*f_id).is_none() {
                errors.push(VerifyError::new(
                    format!("DirectFn names FnId({}), which has no entry", f_id.0),
                    e.span,
                ));
            }
        }
        Resolution::EnumVariant { enum_id, tag } => {
            let ok = m
                .enum_info(*enum_id)
                .and_then(|ei| ei.variant_at(*tag))
                .is_some();
            if !ok {
                errors.push(VerifyError::new(
                    format!("EnumId({}) has no variant with tag {tag}", enum_id.0),
                    e.span,
                ));
            }
        }
        Resolution::Local(id) => {
            if id.0 as usize >= f.locals.len() {
                errors.push(VerifyError::new(
                    format!("local LocalId({}) is out of range", id.0),
                    e.span,
                ));
            }
        }
        Resolution::Param(id) => {
            if *id as usize >= f.params.len() {
                errors.push(VerifyError::new(
                    format!("parameter at index {id} is out of range"),
                    e.span,
                ));
            }
        }
        Resolution::ByName { name, .. } => {
            if !matches!(
                e.kind,
                TirExprKind::Field { .. } | TirExprKind::MethodCall { .. }
            ) {
                errors.push(VerifyError::new(
                    format!("by-name resolution of `{name}` outside a dynamic member access"),
                    e.span,
                ));
            }
        }
        Resolution::StaticField(_)
        | Resolution::InterfaceMember(_)
        | Resolution::RecordSlot(_)
        | Resolution::ModuleSlot { .. }
        | Resolution::Intrinsic(_)
        | Resolution::NativeOp(_)
        | Resolution::NativeDecode { .. }
        | Resolution::NativeGlobal(_)
        | Resolution::Upvalue(_)
        | Resolution::None => {}
    }
}
