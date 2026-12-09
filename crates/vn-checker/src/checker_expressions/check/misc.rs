use super::const_int::closest_name;
use super::Checker;
use crate::checker::recorder::Recorder;
use vn_core::ast::ExprId;
use vn_core::{Diagnostic, ErrorCode, Suggestion};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(super) fn check_pipeline(
        &mut self,
        rec: &mut Recorder,
        left: ExprId,
        right: ExprId,
        bind: &BindResult,
    ) {
        self.check_expr(rec, left, bind);
        let lhs_ty = self.infer_type(rec, left, bind);
        let saved_pipeline = self.cursor.in_pipeline_rhs;
        let saved_pipe_ty = self.cursor.pipeline_value_type.replace(lhs_ty);
        self.cursor.in_pipeline_rhs = true;
        self.check_expr(rec, right, bind);
        self.cursor.in_pipeline_rhs = saved_pipeline;
        self.cursor.pipeline_value_type = saved_pipe_ty;
    }

    pub(super) fn check_range(
        &mut self,
        rec: &mut Recorder,
        start: ExprId,
        end: ExprId,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        self.check_expr(rec, start, bind);
        self.check_expr(rec, end, bind);
        let lo = self.infer_type(rec, start, bind).apparent(&self.ty_table);
        let hi = self.infer_type(rec, end, bind).apparent(&self.ty_table);
        let lo_dynamic = self.reject_dynamic_operand(&lo, "build a range from", range);
        let hi_dynamic = self.reject_dynamic_operand(&hi, "build a range from", range);
        if lo_dynamic || hi_dynamic {
            return;
        }
        let domain_ok = |t: &Type| t.is_error() || *t == Type::Int || *t == Type::Char;
        let same = lo.is_error() || hi.is_error() || lo == hi;
        if !(domain_ok(&lo) && domain_ok(&hi) && same) {
            let lo_s = lo.display(&self.ty_table, &bind.interner);
            let hi_s = hi.display(&self.ty_table, &bind.interner);
            self.emit(
                Diagnostic::error(
                    ErrorCode::TypeMismatch,
                    format!(
                        "range bounds must be both `int` or both `char`, found '{lo_s}' and '{hi_s}'"
                    ),
                )
                .with_range(range),
            );
        }
    }

    pub(super) fn check_tagged_template(
        &mut self,
        rec: &mut Recorder,
        tag: ExprId,
        template: ExprId,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        self.check_expr(rec, tag, bind);
        self.check_expr(rec, template, bind);
        let tag_ty_raw = self.infer_type(rec, tag, bind);
        let tag_ty = tag_ty_raw.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        if let vn_core::TypeKind::Fn(fid) = self.ty_table.get(tag_ty.0) {
            let ret = self.ty_table.get_function(fid).return_type;
            self.record_type(rec, range.start.offset, Type::resolved(ret));
        }
    }

    pub(super) fn check_with_object(
        &mut self,
        rec: &mut Recorder,
        object: ExprId,
        properties: &[vn_core::ast::ObjectProp],
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        self.check_expr(rec, object, bind);
        let obj_ty = self.infer_type(rec, object, bind);
        if !obj_ty.is_error() && !self.has_replaceable_fields(&obj_ty) {
            self.emit(
                Diagnostic::error(
                    ErrorCode::InvalidWithReceiver,
                    format!(
                        "`with` copies a record and replaces its fields, but '{}' has no fields to replace",
                        obj_ty.display(&self.ty_table, &bind.interner)
                    ),
                )
                .with_range(range),
            );
            self.record_type(rec, range.start.offset, obj_ty);
            return;
        }
        let mut replaced: Vec<String> = Vec::new();
        for prop in properties {
            match prop {
                vn_core::ast::ObjectProp::Property {
                    key,
                    value,
                    range: prop_range,
                    ..
                } => {
                    let member = match key {
                        vn_core::ast::PropKey::Identifier(name)
                        | vn_core::ast::PropKey::Str(name) => {
                            if replaced.iter().any(|seen| seen.as_str() == &**name) {
                                self.emit(
                                    Diagnostic::error(
                                        ErrorCode::DuplicateRecordField,
                                        format!("field '{name}' is replaced twice in the same `with`: keep one"),
                                    )
                                    .with_range(*prop_range),
                                );
                            }
                            replaced.push(name.to_string());
                            Some(name.clone())
                        }
                        vn_core::ast::PropKey::Int(_) => {
                            self.emit(
                                Diagnostic::error(
                                    ErrorCode::InvalidWithEntry,
                                    "`with` replaces fields by name: a numeric key names no field",
                                )
                                .with_range(*prop_range),
                            );
                            None
                        }
                    };
                    let expected = match (&member, obj_ty.is_error()) {
                        (Some(name), false) => {
                            self.check_member_access_rights(&obj_ty, name, prop_range, bind);
                            let found = self.find_member_info(&obj_ty, name, bind);
                            if found.is_none() {
                                self.emit(
                                    Diagnostic::error(
                                        ErrorCode::MissingProperty,
                                        format!(
                                            "property '{name}' does not exist on type '{}'",
                                            obj_ty.display(&self.ty_table, &bind.interner)
                                        ),
                                    )
                                    .with_range(*prop_range),
                                );
                            }
                            found.map(|(ty, _)| ty)
                        }
                        (Some(_), true) | (None, _) => None,
                    };
                    self.with_expected(expected, |c| c.check_expr(rec, *value, bind));
                    if let Some(expected) = expected {
                        let actual = self.infer_type(rec, *value, bind);
                        if !actual.is_error()
                            && !self.value_fits(rec, &expected, &actual, Some(*value), Some(bind))
                        {
                            self.emit(
                                Diagnostic::error(
                                    ErrorCode::TypeMismatch,
                                    format!(
                                        "type mismatch: '{}' expects '{}' but got '{}'",
                                        member.as_deref().unwrap_or("?"),
                                        expected.display(&self.ty_table, &bind.interner),
                                        actual.display(&self.ty_table, &bind.interner)
                                    ),
                                )
                                .with_range(*prop_range),
                            );
                        }
                    }
                }
                vn_core::ast::ObjectProp::Spread {
                    argument,
                    range: entry_range,
                } => {
                    self.check_expr(rec, *argument, bind);
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::InvalidWithEntry,
                            "`with` replaces named fields only: a spread entry has no statically known fields",
                        )
                        .with_range(*entry_range),
                    );
                }
            }
        }
        self.record_type(rec, range.start.offset, obj_ty);
    }

    fn has_replaceable_fields(&mut self, ty: &Type) -> bool {
        use vn_core::{BuiltinType, TypeKind};
        let ty = ty.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        match self.ty_table.get(ty.0) {
            TypeKind::Named(..) | TypeKind::Generic(..) => match ty.builtin_of(&self.ty_table) {
                Some(
                    BuiltinType::Array
                    | BuiltinType::Map
                    | BuiltinType::Set
                    | BuiltinType::ReadonlyArray
                    | BuiltinType::ReadonlyMap
                    | BuiltinType::ReadonlySet
                    | BuiltinType::Range
                    | BuiltinType::Bytes
                    | BuiltinType::Task
                    | BuiltinType::TaskHandle
                    | BuiltinType::Generator
                    | BuiltinType::AsyncGenerator
                    | BuiltinType::Class,
                ) => false,
                None => true,
            },
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::Array(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => false,
            TypeKind::Record(_) | TypeKind::Interface(_) | TypeKind::This | TypeKind::Union(_) => {
                true
            }
        }
    }

    pub(super) fn check_meta_access(
        &mut self,
        rec: &mut Recorder,
        target: ExprId,
        expr: ExprId,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        self.check_expr(rec, target, bind);
        if let vn_core::ast::ExprKind::MetaAccess { property, .. } = &self.ast_arena.expr(expr).kind
        {
            let name = bind.interner.resolve(*property);
            if vn_core::MetaKey::of(name).is_none() {
                let known: Vec<String> = vn_core::MetaKey::ALL
                    .iter()
                    .map(|key| format!("::{}", key.name()))
                    .collect();
                self.emit(
                    Diagnostic::error(
                        ErrorCode::MissingProperty,
                        format!(
                            "'::{name}' is not a meta property: the meta properties are {}",
                            known.join(", ")
                        ),
                    )
                    .with_range(range),
                );
            }
        }
        let ty = self.infer_type(rec, expr, bind);
        self.record_type(rec, range.start.offset, ty);
    }

    pub(super) fn check_identifier(
        &mut self,
        rec: &mut Recorder,
        name: vn_core::Atom,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        let name_str = bind.interner.resolve(name);
        if name_str == vn_core::TokenKind::Placeholder.as_str() {
            if !self.cursor.is_assignment_target && !self.cursor.in_pipeline_rhs {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::UnknownSymbol,
                        "cannot use '_' as a value; '_' is the discard placeholder",
                    )
                    .with_range(range),
                );
            } else if self.cursor.in_pipeline_rhs
                && let Some(ty) = self.cursor.pipeline_value_type
            {
                self.record_type(rec, range.start.offset, ty);
            }
            return;
        }

        let scope = bind.scopes.get(self.cursor.current_scope);
        if let Some(sid) = scope.resolve(name, &bind.scopes) {
            self.warn_if_deprecated(sid, name_str, range, bind);
            if bind.arena.get(sid).is_parallel && !self.cursor.callee_position {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::InvalidDecoratorTarget,
                        format!(
                            "'{name_str}' is `@parallel`: it can only be called, because each call starts a worker"
                        ),
                    )
                    .with_range(range),
                );
            }
        }
        if scope.resolve(name, &bind.scopes).is_none() {
            let message = vn_core::ForeignForm::of_word(name_str).map_or_else(
                || format!("undefined variable: {name_str}"),
                |form| form.message_as(name_str),
            );
            let mut diag = Diagnostic::error(ErrorCode::UnknownSymbol, message).with_range(range);
            if let Some(candidate) = closest_name(name_str, scope, &bind.scopes, &bind.interner) {
                diag = diag.with_suggestion(Suggestion::did_you_mean(&candidate, range));
            }
            self.emit(diag);
        }
    }
}
