use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn check_pattern(
        &mut self,
        rec: &mut Recorder,
        pattern: &vn_core::ast::Pattern,
        value_ty: &Type,
        bind: &BindResult,
    ) {
        use vn_core::ast::Pattern;
        if !matches!(pattern, Pattern::Identifier { .. })
            && self.reject_unknown_operand(value_ty, "destructure", *pattern.range())
        {
            return;
        }
        match pattern {
            Pattern::Identifier { name, range, .. } => {
                if bind.interner.resolve(*name) == vn_core::TokenKind::Placeholder.as_str() {
                    return;
                }
                let scope = bind.scopes.get(self.cursor.current_scope);
                if let Some(id) = scope.resolve(*name, &bind.scopes) {
                    self.record_type_with_symbol(rec, range.start.offset, *value_ty, id);
                } else {
                    self.record_type(rec, range.start.offset, *value_ty);
                }
            }
            Pattern::Array { elements, rest, .. } => {
                let shape = self.sequence_shape(
                    value_ty,
                    elements.len(),
                    rest.is_some(),
                    *pattern.range(),
                    bind,
                );
                let (fixed, elem_ty, rest_ty) = (shape.fixed, shape.element, shape.rest);
                if !shape.sequence {
                    return;
                }
                for (at, el) in elements.iter().enumerate() {
                    let Some(el) = el else { continue };
                    let item_ty = match &fixed {
                        Some(items) => items.get(at).copied().unwrap_or(Type::Error),
                        None => elem_ty,
                    };
                    self.check_pattern(rec, &el.pattern, &item_ty, bind);
                }
                if let Some(r) = rest {
                    self.check_pattern(rec, r, &rest_ty, bind);
                }
            }
            Pattern::Object {
                properties, rest, ..
            } => {
                for prop in properties {
                    let key = bind.interner.resolve(prop.key);
                    let defaulted = matches!(prop.value, Pattern::Assignment { .. });
                    if !value_ty.is_error() {
                        self.check_member_access_rights(value_ty, key, prop.value.range(), bind);
                    }
                    if !defaulted
                        && !value_ty.is_error()
                        && !self.member_exists_cached(value_ty, key, bind)
                    {
                        self.emit(
                            vn_core::Diagnostic::error(
                                vn_core::ErrorCode::MissingProperty,
                                format!(
                                    "property '{key}' does not exist on type '{}'",
                                    value_ty.display(&self.ty_table, &bind.interner)
                                ),
                            )
                            .with_range(*prop.value.range()),
                        );
                    }
                    let default_ty = match &prop.value {
                        Pattern::Assignment { right, .. } => {
                            Some(self.infer_type(rec, *right, bind))
                        }
                        Pattern::Identifier { .. }
                        | Pattern::Array { .. }
                        | Pattern::Object { .. }
                        | Pattern::Rest { .. } => None,
                    };
                    let prop_ty = self
                        .find_member_info(value_ty, key, bind)
                        .map(|(t, _)| t)
                        .or(default_ty)
                        .unwrap_or(Type::Error);
                    if !prop.shorthand {
                        let at = prop.range.start.offset;
                        self.record_named_field(rec, at, value_ty, key, prop_ty, bind);
                    }
                    self.check_pattern(rec, &prop.value, &prop_ty, bind);
                }
                if let Some(r) = rest {
                    let extracted: Vec<&str> = properties
                        .iter()
                        .map(|prop| bind.interner.resolve(prop.key))
                        .collect();
                    let rest_ty =
                        self.object_rest_type(rec, value_ty, &extracted, *r.range(), bind);
                    self.check_pattern(rec, r, &rest_ty, bind);
                }
            }
            Pattern::Rest { argument, .. } => self.check_pattern(rec, argument, value_ty, bind),
            Pattern::Assignment { left, right, .. } => {
                self.check_expr(rec, *right, bind);
                self.check_pattern(rec, left, value_ty, bind);
            }
        }
    }

    pub(crate) fn object_rest_type(
        &mut self,
        rec: &mut Recorder,
        value_ty: &Type,
        extracted: &[&str],
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) -> Type {
        let Some(mut fields) =
            self.require_data_fields(value_ty, "take the remaining fields of", range, bind)
        else {
            return Type::Error;
        };
        fields.retain(|(name, _)| !extracted.contains(&name.as_ref()));
        let members = fields
            .iter()
            .map(|(name, ty)| vn_sem::types::ObjectTypeMember::Property {
                name: name.clone(),
                ty: ty.0,
                optional: false,
                readonly: false,
            })
            .collect();
        let ty = Type::record(members, std::sync::Arc::make_mut(&mut self.ty_table));
        rec.desugar.rest_fields.insert(
            range.start.offset,
            vn_sem::output::RestFields { ty, fields },
        );
        ty
    }
}
