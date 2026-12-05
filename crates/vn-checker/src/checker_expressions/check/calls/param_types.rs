use crate::checker::Checker;
use vn_core::TypeKind;
use vn_sem::types::{FunctionParam, Type};

impl<'r> Checker<'r> {
    pub(super) fn accepted_param_type(&mut self, param: &FunctionParam, declared: Type) -> Type {
        if param.optional && !param.is_rest && !declared.is_unresolved() {
            Type::make_nullable(declared, &mut *std::sync::Arc::make_mut(&mut self.ty_table))
        } else {
            declared
        }
    }
}

pub(super) fn compatible_param_type(
    param: &FunctionParam,
    table: &vn_sem::types::CheckerTyTable,
) -> Type {
    if param.is_rest
        && let TypeKind::Array(element) = table.get(param.ty)
    {
        return Type::resolved(element);
    }
    Type::resolved(param.ty)
}

pub(super) fn named_slot_problem(
    label: Option<&str>,
    slot: Option<usize>,
    taken: bool,
) -> Option<String> {
    match (label, slot) {
        (Some(label), None) => Some(format!("no parameter is named '{label}'")),
        (Some(label), Some(_)) if taken => {
            Some(format!("the parameter '{label}' is given more than once"))
        }
        (Some(_), Some(_)) | (None, _) => None,
    }
}
