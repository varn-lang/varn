use super::lower::lower_type;
use super::resolve::NameResolver;
use vn_core::AtomInterner;
use vn_sem::types::{CheckerTyTable, Type};
use vn_tir::{BackendTy, TyTable};

pub fn lower_signature(
    params: &[vn_sem::types::FunctionParam],
    return_type: vn_sem::types::CheckerTyId,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> vn_tir::SigId {
    let lowered = params
        .iter()
        .map(|param| {
            let inner = lower_type(&Type::resolved(param.ty), table, interner, tt, names);
            if inner.admits_null() || !param.optional {
                inner
            } else {
                BackendTy::Nullable(tt.intern(inner))
            }
        })
        .collect();
    let return_ty = lower_type(&Type::resolved(return_type), table, interner, tt, names);
    tt.intern_signature(vn_tir::Signature {
        params: lowered,
        return_ty,
        has_rest: params.last().is_some_and(|param| param.is_rest),
    })
}
