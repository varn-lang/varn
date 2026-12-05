use crate::checker::Checker;
use crate::generic_substitution::map_generics_cached;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::source::SourceRange;
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::{FunctionType, Type};

impl<'r> Checker<'r> {
    pub(super) fn check_type_param_constraints(
        &mut self,
        ft: &FunctionType,
        mapping: &FxHashMap<Arc<str>, Type>,
        range: &SourceRange,
        bind: &BindResult,
    ) {
        for (name, constraint) in ft.type_params.iter().zip(&ft.type_param_constraints) {
            let (Some(constraint), Some(supplied)) = (constraint, mapping.get(name).copied())
            else {
                continue;
            };
            if supplied.is_unresolved() {
                continue;
            }
            let constraint = map_generics_cached(self, &Type::resolved(*constraint), mapping);
            if !self.types_compatible_cached(&constraint, &supplied, Some(bind)) {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::ConstraintViolation,
                        format!(
                            "type '{}' does not satisfy constraint '{}'",
                            supplied.display(&self.ty_table, &bind.interner),
                            constraint.display(&self.ty_table, &bind.interner)
                        ),
                    )
                    .with_range(*range),
                );
            }
        }
    }
}
