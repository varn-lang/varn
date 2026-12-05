use super::recorder::Recorder;
use super::Checker;
use vn_core::ast::{ExprId, TypeNode};
use vn_core::{Atom, Diagnostic, ErrorCode, SourceRange};
use vn_sem::bind::BindResult;

impl Checker<'_> {
    pub(super) fn check_property_initializer(
        &mut self,
        rec: &mut Recorder,
        key: Atom,
        type_ann: Option<&TypeNode>,
        init: Option<ExprId>,
        range: SourceRange,
        bind: &BindResult,
    ) {
        let Some(init) = init else {
            return;
        };
        let Some(annotation) = type_ann else {
            self.check_expr(rec, init, bind);
            return;
        };
        let declared = self.resolve_type_node_cached(annotation, bind);
        self.with_expected(Some(declared), |checker| {
            checker.check_expr(rec, init, bind);
            let given = checker.infer_type(rec, init, bind);
            if checker.value_fits(rec, &declared, &given, Some(init), Some(bind)) {
                return;
            }
            let key = bind.interner.resolve(key);
            let declared = declared.display(&checker.ty_table, &bind.interner);
            let given = given.display(&checker.ty_table, &bind.interner);
            checker.emit(
                Diagnostic::error(
                    ErrorCode::TypeMismatch,
                    format!(
                        "type mismatch: property '{key}' is declared as '{declared}' but initialised with '{given}'"
                    ),
                )
                .with_range(range),
            );
        });
    }
}
