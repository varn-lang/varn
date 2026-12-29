use super::Checker;
use crate::checker::recorder::Recorder;
use crate::checker_expressions::patterns::SequenceShape;
use std::sync::Arc;
use vn_core::ast::{ArrayEl, ExprId, ExprKind, ObjectProp, PropKey};
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl Checker<'_> {
    pub(super) fn check_destructuring_assign(
        &mut self,
        rec: &mut Recorder,
        target: ExprId,
        value: ExprId,
        bind: &BindResult,
    ) {
        self.check_expr(rec, value, bind);
        let value_ty = self.infer_type(rec, value, bind);
        self.check_destructure_target(rec, target, value_ty, bind);
    }

    fn check_destructure_target(
        &mut self,
        rec: &mut Recorder,
        target: ExprId,
        ty: Type,
        bind: &BindResult,
    ) {
        let arena = self.ast_arena;
        let range = arena.expr(target).range;
        if matches!(
            arena.expr(target).kind,
            ExprKind::Array { .. } | ExprKind::Object { .. }
        ) && self.reject_unknown_operand(&ty, "destructure", range)
        {
            return;
        }
        match &arena.expr(target).kind {
            ExprKind::Array { elements } => {
                let fixed_count = elements
                    .iter()
                    .filter(|e| !matches!(e, ArrayEl::Spread(_)))
                    .count();
                let has_rest = fixed_count != elements.len();
                let shape = self.sequence_shape(&ty, fixed_count, has_rest, range, bind);
                for (at, element) in elements.iter().enumerate() {
                    match element {
                        ArrayEl::Expr(e) => {
                            let item = Self::sequence_item(&shape, at);
                            self.check_destructure_target(rec, *e, item, bind);
                        }
                        ArrayEl::Spread(e) => {
                            self.check_destructure_target(rec, *e, shape.rest, bind);
                        }
                        ArrayEl::Hole => {
                            self.emit(
                                vn_core::Diagnostic::error(
                                    vn_core::ErrorCode::InvalidStatement,
                                    vn_core::ForeignForm::ArrayHole.message(),
                                )
                                .with_range(range),
                            );
                        }
                    }
                }
            }
            ExprKind::Object { properties, .. } => {
                let named: Vec<&str> = properties
                    .iter()
                    .filter_map(|property| match property {
                        ObjectProp::Property {
                            key: PropKey::Identifier(name) | PropKey::Str(name),
                            ..
                        } => Some(name.as_str()),
                        ObjectProp::Property {
                            key: PropKey::Int(_),
                            ..
                        }
                        | ObjectProp::Spread { .. } => None,
                    })
                    .collect();
                for property in properties {
                    self.check_destructure_property(rec, property, &named, &ty, bind);
                }
            }
            ExprKind::Assign {
                op: vn_core::ast::AssignOp::Assign,
                target: inner,
                value: default,
            } => {
                let present = if ty.is_error() {
                    ty
                } else {
                    ty.non_nullified(Arc::make_mut(&mut self.ty_table))
                };
                let expected = (!present.is_error()).then_some(present);
                self.with_expected(expected, |c| c.check_expr(rec, *default, bind));
                self.check_destructure_target(rec, *inner, present, bind);
            }
            ExprKind::IntLiteral { .. }
            | ExprKind::FloatLiteral { .. }
            | ExprKind::BigIntLiteral { .. }
            | ExprKind::DecimalLiteral { .. }
            | ExprKind::StrLiteral { .. }
            | ExprKind::CharLiteral { .. }
            | ExprKind::BoolLiteral { .. }
            | ExprKind::NullLiteral
            | ExprKind::Template { .. }
            | ExprKind::TaggedTemplate { .. }
            | ExprKind::Identifier { .. }
            | ExprKind::Missing
            | ExprKind::This
            | ExprKind::Super
            | ExprKind::ImportMeta(_)
            | ExprKind::Unary { .. }
            | ExprKind::Update { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Member { .. }
            | ExprKind::Call { .. }
            | ExprKind::New { .. }
            | ExprKind::Function { .. }
            | ExprKind::Arrow { .. }
            | ExprKind::Sequence { .. }
            | ExprKind::Paren { .. }
            | ExprKind::Await { .. }
            | ExprKind::Yield { .. }
            | ExprKind::Spread { .. }
            | ExprKind::Pipeline { .. }
            | ExprKind::Range { .. }
            | ExprKind::NonNull { .. }
            | ExprKind::Try { .. }
            | ExprKind::As { .. }
            | ExprKind::Match { .. }
            | ExprKind::Is { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => self.check_destructure_leaf(rec, target, ty, bind),
        }
    }

    fn check_destructure_property(
        &mut self,
        rec: &mut Recorder,
        property: &ObjectProp,
        named: &[&str],
        ty: &Type,
        bind: &BindResult,
    ) {
        match property {
            ObjectProp::Property {
                key,
                value,
                shorthand,
                range,
            } => {
                let member = match key {
                    PropKey::Identifier(name) | PropKey::Str(name) => name.clone(),
                    PropKey::Int(_) => {
                        self.emit(
                            Diagnostic::error(
                                ErrorCode::NotAssignable,
                                "a destructuring target names its fields: a numeric key names no field",
                            )
                            .with_range(*range),
                        );
                        return;
                    }
                };
                let member_ty = if ty.is_error() {
                    Type::Error
                } else if let Some((found, _)) = self.find_member_info(ty, &member, bind) {
                    found
                } else {
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::MissingProperty,
                            format!(
                                "property '{member}' does not exist on type '{}'",
                                ty.display(&self.ty_table, &bind.interner)
                            ),
                        )
                        .with_range(*range),
                    );
                    Type::Error
                };
                if !shorthand {
                    let at = range.start.offset;
                    self.record_named_field(rec, at, ty, &member, member_ty, bind);
                }
                self.check_destructure_target(rec, *value, member_ty, bind);
            }
            ObjectProp::Spread { argument, .. } => {
                let range = self.ast_arena.expr(*argument).range;
                let rest = self.object_rest_type(rec, ty, named, range, bind);
                self.check_destructure_target(rec, *argument, rest, bind);
            }
        }
    }

    fn sequence_item(shape: &SequenceShape, at: usize) -> Type {
        match &shape.fixed {
            Some(items) => items.get(at).copied().unwrap_or(Type::Error),
            None => shape.element,
        }
    }

    fn check_destructure_leaf(
        &mut self,
        rec: &mut Recorder,
        leaf: ExprId,
        item_ty: Type,
        bind: &BindResult,
    ) {
        let arena = self.ast_arena;
        let range = arena.expr(leaf).range;
        if !matches!(
            arena.expr(leaf).kind,
            ExprKind::Identifier { .. } | ExprKind::Member { .. }
        ) {
            self.emit(
                Diagnostic::error(
                    ErrorCode::NotAssignable,
                    "invalid destructuring target: only variables and members can be assigned",
                )
                .with_range(range),
            );
            return;
        }
        let prev = self.cursor.is_assignment_target;
        self.cursor.is_assignment_target = true;
        self.check_expr(rec, leaf, bind);
        self.cursor.is_assignment_target = prev;
        self.check_extension_assignment(rec, leaf, bind);
        if let ExprKind::Identifier { name } = &arena.expr(leaf).kind {
            self.check_reassignable(*name, range, bind);
        }
        let target_ty = self.assign_target_type(rec, leaf, bind);
        if !target_ty.is_error()
            && !item_ty.is_error()
            && !self.types_compatible_cached(&target_ty, &item_ty, Some(bind))
        {
            self.emit(
                Diagnostic::error(
                    ErrorCode::TypeMismatch,
                    format!(
                        "type mismatch: cannot assign '{}' to '{}'",
                        item_ty.display(&self.ty_table, &bind.interner),
                        target_ty.display(&self.ty_table, &bind.interner)
                    ),
                )
                .with_range(range),
            );
        }
        self.check_pure_assign_target(leaf, range, bind);
    }
}
