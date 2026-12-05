use crate::checker::Checker;
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

pub(crate) struct SequenceShape {
    pub fixed: Option<Vec<Type>>,
    pub element: Type,
    pub rest: Type,
    pub sequence: bool,
}

impl Checker<'_> {
    pub(crate) fn sequence_shape(
        &mut self,
        value_ty: &Type,
        tuple_pattern: bool,
        element_count: usize,
        has_rest: bool,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) -> SequenceShape {
        let fixed: Option<Vec<Type>> =
            if let vn_core::TypeKind::Tuple(items) = self.ty_table.get(value_ty.0) {
                Some(
                    self.ty_table
                        .get_list(items)
                        .iter()
                        .map(|item| Type::resolved(*item))
                        .collect(),
                )
            } else {
                None
            };
        let value_is_array = matches!(self.ty_table.get(value_ty.0), vn_core::TypeKind::Array(_));
        let element = match &fixed {
            Some(_) => Some(Type::Error),
            None => self.positional_element(value_ty),
        };
        let Some(element) = element else {
            self.emit(
                vn_core::Diagnostic::error(
                    vn_core::ErrorCode::TypeMismatch,
                    format!(
                        "'{}' is neither an array nor a tuple, so it cannot be destructured by position",
                        value_ty.display(&self.ty_table, &bind.interner)
                    ),
                )
                .with_range(range),
            );
            return SequenceShape {
                fixed,
                element: Type::Error,
                rest: Type::Error,
                sequence: false,
            };
        };
        if tuple_pattern && value_is_array {
            self.emit(
                vn_core::Diagnostic::error(
                    vn_core::ErrorCode::TypeMismatch,
                    format!(
                        "'{}' is an array: destructure it with [a, b], not #[a, b]",
                        value_ty.display(&self.ty_table, &bind.interner)
                    ),
                )
                .with_range(range),
            );
        } else if !tuple_pattern && fixed.is_some() {
            self.emit(
                vn_core::Diagnostic::error(
                    vn_core::ErrorCode::TypeMismatch,
                    format!(
                        "'{}' is a tuple: destructure it with #[a, b], not [a, b]",
                        value_ty.display(&self.ty_table, &bind.interner)
                    ),
                )
                .with_range(range),
            );
        }
        if let Some(items) = &fixed {
            let arity_ok = if has_rest {
                element_count <= items.len()
            } else {
                element_count == items.len()
            };
            if !arity_ok {
                self.emit(
                    vn_core::Diagnostic::error(
                        vn_core::ErrorCode::TupleIndexOutOfBounds,
                        format!(
                            "this pattern destructures {} elements, but '{}' has {}",
                            element_count,
                            value_ty.display(&self.ty_table, &bind.interner),
                            items.len()
                        ),
                    )
                    .with_range(range),
                );
            }
        }
        let rest = self.rest_of(value_ty, fixed.as_deref(), element, element_count);
        SequenceShape {
            fixed,
            element,
            rest,
            sequence: true,
        }
    }

    fn rest_of(
        &mut self,
        value_ty: &Type,
        fixed: Option<&[Type]>,
        element: Type,
        taken: usize,
    ) -> Type {
        let table = &mut *std::sync::Arc::make_mut(&mut self.ty_table);
        if let Some(items) = fixed {
            let tail: Vec<_> = items.iter().skip(taken).map(|item| item.0).collect();
            let list = table.intern_list(&tail);
            return Type::resolved(table.intern(vn_core::TypeKind::Tuple(list)));
        }
        if value_ty.sequence_element(table).is_some() {
            return Type::array(element, table);
        }
        element
    }

    fn positional_element(&self, value_ty: &Type) -> Option<Type> {
        if let Some(element) = value_ty.sequence_element(&self.ty_table) {
            return Some(element);
        }
        let kind = self.ty_table.get(value_ty.0);
        if matches!(
            kind,
            vn_core::TypeKind::Primitive(vn_core::LangPrimitive::Str)
        ) || matches!(
            kind,
            vn_core::TypeKind::Literal(vn_core::TypeLiteral::Str(_))
        ) {
            return Some(Type::Str);
        }
        if matches!(
            kind,
            vn_core::TypeKind::Primitive(
                vn_core::LangPrimitive::Dynamic | vn_core::LangPrimitive::Error
            )
        ) {
            return Some(*value_ty);
        }
        None
    }
}
