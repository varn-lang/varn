use crate::ty::NameResolver;
use crate::ty::{lower_signature, lower_type};
use vn_core::{AtomInterner, TypeKind};
use vn_sem::types::{CheckerTyTable, Type};
use vn_tir::{BackendTy, Signature, TyTable};

pub(crate) fn intern_signature(
    ty: &Type,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> vn_tir::SigId {
    match table.get(ty.0) {
        TypeKind::Fn(function) => {
            let function = table.get_function(function);
            lower_signature(
                &function.params,
                function.return_type,
                table,
                interner,
                tt,
                names,
            )
        }
        TypeKind::Primitive(_)
        | TypeKind::Literal(_)
        | TypeKind::This
        | TypeKind::Array(_)
        | TypeKind::Union(_)
        | TypeKind::Intersection(_)
        | TypeKind::Tuple(_)
        | TypeKind::Named(..)
        | TypeKind::Generic(..)
        | TypeKind::Record(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => tt.intern_signature(Signature {
            params: vec![],
            return_ty: BackendTy::Dynamic(vn_tir::DynReason::Unrecorded),
            has_rest: false,
        }),
    }
}

pub(crate) fn accessor_signature(
    kind: vn_core::AccessorKind,
    property: &Type,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> vn_tir::SigId {
    let value = lower_type(property, table, interner, tt, names);
    let (params, return_ty) = match kind {
        vn_core::AccessorKind::Get => (vec![], value),
        vn_core::AccessorKind::Set => (vec![value], BackendTy::Void),
    };
    tt.intern_signature(Signature {
        params,
        return_ty,
        has_rest: false,
    })
}
