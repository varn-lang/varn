use super::*;

impl<'r> Checker<'r> {
    pub(super) fn cast_related(
        &mut self,
        rec: &mut Recorder,
        source: &Type,
        target: &Type,
        expression: Option<ExprId>,
        bind: &BindResult,
    ) -> bool {
        let source_base = source.apparent(&self.ty_table);
        let target_base = target.apparent(&self.ty_table);
        if source_base.is_error()
            || (!self.open_parameters(*source, bind).is_empty()
                && self.open_parameters(*target, bind).is_empty())
            || target_base.is_error()
            || (source_base.is_numeric() && target_base.is_numeric())
            || (target_base.is_int() && self.is_enum_type_of(&source_base, bind))
            || self.value_fits(rec, target, source, expression, Some(bind))
            || self.value_fits(rec, source, target, None, Some(bind))
        {
            return true;
        }
        if let vn_core::TypeKind::Unique(_, _, base) = self.ty_table.get(source_base.0)
            && Type::primitive(base, Arc::make_mut(&mut self.ty_table)) == target_base
        {
            return true;
        }
        if let vn_core::TypeKind::Unique(_, _, base) = self.ty_table.get(target_base.0) {
            let base = Type::primitive(base, Arc::make_mut(&mut self.ty_table));
            if self.value_fits(rec, &base, source, expression, Some(bind)) {
                return true;
            }
        }
        let members_of = |checker: &Self, t: &Type| -> Option<Vec<Type>> {
            match checker.ty_table.get(t.0) {
                vn_core::TypeKind::Union(list) => Some(
                    checker
                        .ty_table
                        .get_list(list)
                        .iter()
                        .map(|m| Type::resolved(*m))
                        .collect(),
                ),
                vn_core::TypeKind::Primitive(_)
                | vn_core::TypeKind::Unique(..)
                | vn_core::TypeKind::Literal(_)
                | vn_core::TypeKind::This
                | vn_core::TypeKind::Array(_)
                | vn_core::TypeKind::Tuple(_)
                | vn_core::TypeKind::Named(..)
                | vn_core::TypeKind::Generic(..)
                | vn_core::TypeKind::Fn(_)
                | vn_core::TypeKind::Record(_)
                | vn_core::TypeKind::Interface(_)
                | vn_core::TypeKind::EnumVariant { .. }
                | vn_core::TypeKind::TypePredicate { .. } => None,
            }
        };
        if let Some(members) = members_of(self, &source_base) {
            return members
                .iter()
                .any(|m| self.cast_related(rec, m, &target_base, None, bind));
        }
        if let Some(members) = members_of(self, &target_base) {
            return members
                .iter()
                .any(|m| self.cast_related(rec, &source_base, m, None, bind));
        }
        if let (vn_core::TypeKind::Array(a), vn_core::TypeKind::Array(b)) = (
            self.ty_table.get(source_base.0),
            self.ty_table.get(target_base.0),
        ) {
            return self.cast_related(rec, &Type::resolved(a), &Type::resolved(b), None, bind);
        }
        false
    }

    pub(in super::super) fn check_as_cast(
        &mut self,
        rec: &mut Recorder,
        at: ExprId,
        expression: ExprId,
        type_ann: &vn_core::ast::TypeNode,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        let written = self.resolve_type_node_cached(type_ann, bind);
        let source = self.infer_type(rec, expression, bind);
        let target = if matches!(type_ann.kind, vn_core::TypeKind::Named(..)) {
            self.tested_type(source, written, bind)
        } else {
            written
        };
        let source = if source == Type::Undetermined {
            Type::Unknown
        } else {
            source
        };
        if !self.open_parameters(target, bind).is_empty() {
            if source.0 == target.0
                || source == Type::Never
                || self.value_fits(rec, &target, &source, Some(expression), Some(bind))
                || rec.decoder_returns.contains(&at.index())
            {
                return;
            }
            self.emit(Diagnostic::error(ErrorCode::InvalidAsCast,
                "cannot check a cast to an unresolved type parameter; preserve its type or decode at a concrete call site")
                .with_range(range));
            return;
        }
        if !self.value_fits(rec, &target, &source, Some(expression), Some(bind))
            && self.is_another_collection(source, target, bind)
        {
            let source_s = source.display(&self.ty_table, &bind.interner);
            let target_s = target.display(&self.ty_table, &bind.interner);
            self.emit(
                Diagnostic::error(
                    ErrorCode::InvalidAsCast,
                    format!(
                        "a '{source_s}' is never a '{target_s}': a collection keeps its element type; convert the elements"
                    ),
                )
                .with_range(range),
            );
            return;
        }
        if self.cast_related(rec, &source, &target, Some(expression), bind) {
            return;
        }
        let source_s = source.display(&self.ty_table, &bind.interner);
        let target_s = target.display(&self.ty_table, &bind.interner);
        self.emit(
            Diagnostic::error(
                ErrorCode::InvalidAsCast,
                format!("cannot convert '{source_s}' to '{target_s}' with 'as': the types are unrelated"),
            )
            .with_range(range),
        );
    }
}
