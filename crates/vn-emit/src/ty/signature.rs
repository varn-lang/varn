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
            match inner {
                BackendTy::Dynamic(_) | BackendTy::Nullable(_) => inner,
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
                | BackendTy::Record(_)
                | BackendTy::Enum(..)
                | BackendTy::Fn(_)
                | BackendTy::Void
                | BackendTy::Never => {
                    if param.optional {
                        BackendTy::Nullable(tt.intern(inner))
                    } else {
                        inner
                    }
                }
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
