use super::super::Checker;
use super::assigned_targets::{assigned_in_stmt, AssignedTargets};
use crate::checker::places::Place;
use crate::checker::recorder::Recorder;
use vn_core::ast::destructure::{destructure_parts, is_destructuring_assign};
use vn_core::ast::operators::LogicalOp;
use vn_core::ast::{AssignOp, ExprId, ExprKind, StmtId, StmtKind};
use vn_core::Atom;
use vn_sem::bind::BindResult;
use vn_sem::symbol::SymbolId;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn forget_symbol(&mut self, rec: &Recorder, id: SymbolId, bind: &BindResult) {
        let declared = rec
            .symbol_types
            .get(&id)
            .copied()
            .or_else(|| bind.arena.get(id).ty)
            .unwrap_or(Type::Unknown);
        self.narrow
            .narrowed
            .retain(|place, _| place.root != Some(id) || place.path.is_empty());
        self.forget_alias_facts(|place| place.root == Some(id));
        if let Some(stack) = self.narrow.narrowed.get_mut(&Place::symbol(id)) {
            for held in stack.iter_mut() {
                *held = declared;
            }
        }
        self.mark_infer_env_dirty();
    }

    pub(crate) fn forget_field(&mut self, name: &str) {
        let writes = |place: &Place| place.path.iter().any(|field| field.as_ref() == name);
        self.narrow.narrowed.retain(|place, _| !writes(place));
        self.forget_alias_facts(writes);
        self.mark_infer_env_dirty();
    }

    pub(crate) fn forget_all_members(&mut self) {
        self.narrow
            .narrowed
            .retain(|place, _| place.path.is_empty());
        self.forget_alias_facts(|place| !place.path.is_empty());
        self.mark_infer_env_dirty();
    }

    fn forget_alias_facts(&mut self, changed: impl Fn(&Place) -> bool) {
        for alias in self.narrow.aliases.values_mut() {
            alias.when_true.retain(|(place, _)| !changed(place));
            alias.when_false.retain(|(place, _)| !changed(place));
        }
    }

    fn forget_name(&mut self, rec: &Recorder, name: Atom, bind: &BindResult) {
        let Some(id) = bind
            .scopes
            .get(self.cursor.current_scope)
            .resolve(name, &bind.scopes)
        else {
            return;
        };
        self.forget_symbol(rec, id, bind);
    }

    pub(crate) fn forget_assigned_target(
        &mut self,
        rec: &Recorder,
        op: AssignOp,
        target: ExprId,
        bind: &BindResult,
    ) {
        let arena = self.ast_arena;
        let leaves = if is_destructuring_assign(arena, op, target) {
            destructure_parts(arena, target).leaves
        } else {
            vec![target]
        };
        for leaf in leaves {
            let kind = &arena.expr(leaf).kind;
            if let ExprKind::Identifier { name } = kind {
                self.forget_name(rec, *name, bind);
            } else if let ExprKind::Member {
                property,
                computed: false,
                ..
            } = kind
                && let ExprKind::Identifier { name } = &arena.expr(*property).kind
            {
                self.forget_field(bind.interner.resolve(*name));
            } else {
                self.forget_all_members();
            }
        }
    }

    pub(crate) fn forget_loop_assignments(
        &mut self,
        rec: &Recorder,
        stmt: StmtId,
        bind: &BindResult,
    ) {
        let mut targets = AssignedTargets::empty();
        assigned_in_stmt(stmt, self.ast_arena, &mut targets);
        for name in targets.vars {
            self.forget_name(rec, name, bind);
        }
        for property in targets.properties {
            if let Some(name) = self.property_name(property, bind) {
                self.forget_field(&name);
            }
        }
        if targets.runs_code || matches!(self.ast_arena.stmt(stmt).kind, StmtKind::ForOf { .. }) {
            self.forget_after_suspension(rec, bind);
        }
    }

    pub(crate) fn narrowing_after_assignment(
        &mut self,
        rec: &mut Recorder,
        stmt: StmtId,
        bind: &BindResult,
    ) -> Vec<(Place, Type)> {
        let StmtKind::Expr { expression } = &self.ast_arena.stmt(stmt).kind else {
            return Vec::new();
        };
        let ExprKind::Assign { op, target, value } = &self.ast_arena.expr(*expression).kind else {
            return Vec::new();
        };
        let fills = match op {
            AssignOp::Assign
            | AssignOp::Logical(LogicalOp::Nullish)
            | AssignOp::Logical(LogicalOp::Or) => true,
            AssignOp::Logical(LogicalOp::And) | AssignOp::Compound(_) => false,
        };
        if !fills {
            return Vec::new();
        }
        let (target, value) = (*target, *value);
        let Some(place) = self.place_of(rec, target, bind) else {
            return Vec::new();
        };
        let declared = self.declared_place_type(rec, target, &place, bind);
        if declared.is_error() || !declared.is_nullable(&self.ty_table) {
            return Vec::new();
        }
        let given = self.infer_type(rec, value, bind);
        if given.is_error() || given.is_nullable(&self.ty_table) || given == Type::Null {
            return Vec::new();
        }
        let present = declared.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        vec![(place, present)]
    }
}
