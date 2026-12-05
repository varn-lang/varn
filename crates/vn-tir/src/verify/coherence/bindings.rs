use super::assign::assignable;
use crate::node::{Span, TirExpr};
use crate::ty::BackendTy;
use crate::verify::VerifyError;
use crate::{TirFunction, TirModule};

pub(super) fn check_condition(
    _m: &TirModule,
    context: &str,
    cond: &TirExpr,
    errors: &mut Vec<VerifyError>,
) {
    if matches!(cond.ty, BackendTy::Dynamic(_)) {
        return;
    }

    if cond.ty != BackendTy::Bool {
        errors.push(VerifyError::new(
            format!("{context} condition must be Bool, node says {:?}", cond.ty),
            cond.span,
        ));
    }
}

pub(super) fn check_let(
    m: &TirModule,
    declared_ty: BackendTy,
    init: &TirExpr,
    errors: &mut Vec<VerifyError>,
) {
    if !assignable(m, init.ty, declared_ty) {
        errors.push(VerifyError::new(
            format!(
                "let binding declares {:?}, initializer is {:?}",
                declared_ty, init.ty
            ),
            init.span,
        ));
    }
}

pub(super) fn check_return(
    m: &TirModule,
    f: &TirFunction,
    returned: &TirExpr,
    errors: &mut Vec<VerifyError>,
) {
    let Some(expected) = f.body_return_ty(&m.types) else {
        return;
    };
    if !assignable(m, returned.ty, expected) {
        errors.push(VerifyError::new(
            format!(
                "function `{}` declares return type {:?}, returned {:?}",
                f.name, expected, returned.ty
            ),
            returned.span,
        ));
    }
}

pub(super) fn check_return_none(m: &TirModule, f: &TirFunction, errors: &mut Vec<VerifyError>) {
    let Some(expected) = f.body_return_ty(&m.types) else {
        return;
    };
    if matches!(expected, BackendTy::Dynamic(_)) {
        return;
    }

    if expected != BackendTy::Void {
        errors.push(VerifyError::new(
            format!(
                "function `{}` declares return type {:?}, bare return is Void",
                f.name, expected
            ),
            Span::EMPTY,
        ));
    }
}
