use crate::checker::places::Place;
use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{Arg, ExprId, ExprKind};
use vn_core::{Atom, Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::symbol::SymbolId;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn predicate_subject(&self, bind: &BindResult) -> Option<(Atom, Type, bool)> {
        let expected = self.cursor.expected_return_type?;
        let TypeKind::TypePredicate {
            parameter_name,
            target_type,
            asserts,
        } = self.ty_table.get(expected.0)
        else {
            return None;
        };
        let name = self.resolve_bind_atom(bind, parameter_name);
        Some((
            bind.interner.get(&name)?,
            Type::resolved(target_type),
            asserts,
        ))
    }

    pub(crate) fn check_predicate_return(
        &mut self,
        rec: &mut Recorder,
        value: ExprId,
        bind: &BindResult,
    ) {
        let Some((name, target, false)) = self.predicate_subject(bind) else {
            return;
        };
        let Some(subject) = bind
            .scopes
            .get(self.cursor.current_scope)
            .resolve(name, &bind.scopes)
        else {
            return;
        };
        if self.states_the_predicate(rec, value, subject, target, bind) {
            return;
        }
        let literal = if let ExprKind::BoolLiteral { value } = self.ast_arena.expr(value).kind {
            Some(value)
        } else {
            None
        };
        let holds = literal == Some(false) || {
            let held = self.subject_when(rec, subject, value, true, bind);
            held.is_never() || self.types_compatible_cached(&target, &held, Some(bind))
        };
        let excluded = literal == Some(true) || {
            let held = self.subject_when(rec, subject, value, false, bind);
            held.is_never() || self.never_the_target(held, target, bind)
        };
        if holds && excluded {
            return;
        }
        let shown = target.display(&self.ty_table, &bind.interner).to_string();
        let subject_name = bind.interner.resolve(name);
        let broken = if holds {
            format!("'{subject_name}' can still be '{shown}' when this is false")
        } else {
            format!("this can be true while '{subject_name}' is not '{shown}'")
        };
        self.emit(
            Diagnostic::error(
                ErrorCode::TypeMismatch,
                format!("the predicate is not proved: {broken}"),
            )
            .with_range(self.ast_arena.expr(value).range),
        );
    }

    pub(crate) fn asserting(&self, bind: &BindResult) -> bool {
        matches!(self.predicate_subject(bind), Some((_, _, true)))
    }

    pub(crate) fn check_assertion_exit(
        &mut self,
        rec: &mut Recorder,
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        let Some((name, target, true)) = self.predicate_subject(bind) else {
            return;
        };
        let Some(subject) = bind
            .scopes
            .get(self.cursor.current_scope)
            .resolve(name, &bind.scopes)
        else {
            return;
        };
        let place = Place::symbol(subject);
        let held = self
            .narrowed_type(&place)
            .or_else(|| rec.symbol_types.get(&subject).copied())
            .or_else(|| bind.arena.get(subject).ty)
            .unwrap_or(Type::Dynamic);
        if held.is_never() || self.types_compatible_cached(&target, &held, Some(bind)) {
            return;
        }
        let shown = target.display(&self.ty_table, &bind.interner).to_string();
        self.emit(
            Diagnostic::error(
                ErrorCode::TypeMismatch,
                format!(
                    "the assertion is not proved: this returns while '{}' may not be '{shown}'",
                    bind.interner.resolve(name)
                ),
            )
            .with_range(range),
        );
    }

    fn states_the_predicate(
        &mut self,
        rec: &mut Recorder,
        value: ExprId,
        subject: SymbolId,
        target: Type,
        bind: &BindResult,
    ) -> bool {
        let arena = self.ast_arena;
        let kind = &arena.expr(value).kind;
        if let ExprKind::Paren { expression } = kind {
            return self.states_the_predicate(rec, *expression, subject, target, bind);
        }
        if let ExprKind::Is {
            expression,
            type_ann,
        } = kind
        {
            let tested = self.resolve_type_node_cached(type_ann, bind);
            return tested == target && self.names_symbol(*expression, subject, bind);
        }
        let ExprKind::Call { callee, args, .. } = kind else {
            return false;
        };
        let callee_ty = self.infer_type(rec, *callee, bind);
        let TypeKind::Fn(id) = self.ty_table.get(callee_ty.0) else {
            return false;
        };
        let function = self.ty_table.get_function(id);
        let TypeKind::TypePredicate {
            target_type,
            asserts: false,
            ..
        } = self.ty_table.get(function.return_type)
        else {
            return false;
        };
        let [Arg::Positional(argument)] = args.as_slice() else {
            return false;
        };
        target_type == target.0 && self.names_symbol(*argument, subject, bind)
    }

    fn names_symbol(&self, expr: ExprId, subject: SymbolId, bind: &BindResult) -> bool {
        let ExprKind::Identifier { name } = &self.ast_arena.expr(expr).kind else {
            return false;
        };
        bind.scopes
            .get(self.cursor.current_scope)
            .resolve(*name, &bind.scopes)
            == Some(subject)
    }

    fn subject_when(
        &mut self,
        rec: &mut Recorder,
        subject: SymbolId,
        value: ExprId,
        taken: bool,
        bind: &BindResult,
    ) -> Type {
        let place = Place::symbol(subject);
        let facts = self.extract_narrowings(rec, value, bind, taken);
        facts
            .iter()
            .rev()
            .find(|(held, _)| *held == place)
            .map(|(_, ty)| *ty)
            .or_else(|| self.narrowed_type(&place))
            .or_else(|| rec.symbol_types.get(&subject).copied())
            .or_else(|| bind.arena.get(subject).ty)
            .unwrap_or(Type::Dynamic)
    }

    fn never_the_target(&mut self, held: Type, target: Type, bind: &BindResult) -> bool {
        if let TypeKind::Union(list) = self.ty_table.get(held.0) {
            let members: Vec<Type> = self
                .ty_table
                .get_list(list)
                .iter()
                .map(|id| Type::resolved(*id))
                .collect();
            return members
                .into_iter()
                .all(|member| self.never_the_target(member, target, bind));
        }
        !held.is_dynamic()
            && !self.types_compatible_cached(&target, &held, Some(bind))
            && !self.types_compatible_cached(&held, &target, Some(bind))
    }
}
