use vn_core::ast::{ExprKind, ObjectProp, PropKey};

use std::sync::Arc;
use vn_sem::types::{ClassMemberInfo, ClassMemberKind};

impl<'r> super::super::Binder<'r> {
    pub(crate) fn collect_object_members(&mut self, props: &[ObjectProp]) -> Vec<ClassMemberInfo> {
        use vn_core::TypeKind;

        let mut out = Vec::new();
        for prop in props {
            let range = prop.range();
            let member = match prop {
                ObjectProp::Property { key, value, .. } => {
                    let value = *value;
                    let name = match key {
                        PropKey::Identifier(s) | PropKey::Str(s) => Arc::from(s.as_str()),
                        PropKey::Int(_) | PropKey::Computed(_) => continue,
                    };
                    let ty = self.infer_expr_type_self(value);
                    let nested_members = if let ExprKind::Object { properties, .. } =
                        &self.ast_arena.expr(value).kind
                    {
                        let properties = properties.clone();
                        self.collect_object_members(&properties)
                    } else {
                        Vec::new()
                    };

                    let kind = if matches!(self.ty_table.get(ty.0), TypeKind::Fn(_)) {
                        ClassMemberKind::Method
                    } else {
                        ClassMemberKind::Property
                    };

                    Some(ClassMemberInfo {
                        name,
                        kind,
                        is_async: false,
                        is_generator: false,
                        is_static: false,
                        is_optional: false,
                        line: range.start.line.saturating_sub(1),
                        col: range.start.column,
                        offset: range.start.offset,
                        ty,
                        members: nested_members,
                        visibility: None,
                        is_abstract: false,
                        is_readonly: false,
                        is_override: false,
                        symbol_id: None,
                        ..Default::default()
                    })
                }
                ObjectProp::Spread { .. } => continue,
            };
            if let Some(m) = member {
                out.push(m);
            }
        }
        out
    }
}
