use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::operators::UnaryOp;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::TypeKind;
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn bool_literal(&mut self, value: bool) -> Type {
        let table = std::sync::Arc::make_mut(&mut self.ty_table);
        Type::resolved(
            table.intern(vn_core::TypeKind::Literal(vn_core::TypeLiteral::Bool(
                value,
            ))),
        )
    }

    pub(crate) fn true_literal(&mut self) -> Type {
        self.bool_literal(true)
    }

    pub(crate) fn narrowing_after_assertion(
        &mut self,
        rec: &mut Recorder,
        stmt: vn_core::ast::StmtId,
        bind: &BindResult,
    ) -> Vec<(crate::checker::places::Place, Type)> {
        let mut out = Vec::new();
        let vn_core::ast::StmtKind::Expr { expression } = &self.ast_arena.stmt(stmt).kind else {
            return out;
        };
        let ExprKind::Call {
            callee,
            args,
            optional: false,
            ..
        } = &self.ast_arena.expr(*expression).kind
        else {
            return out;
        };
        let (callee, args) = (*callee, args.clone());
        let callee_ty = self.infer_type(rec, callee, bind);
        let vn_core::TypeKind::Fn(id) = self.ty_table.get(callee_ty.0) else {
            return out;
        };
        let returned = self.ty_table.get_function(id).return_type;
        if let vn_core::TypeKind::TypePredicate { asserts: true, .. } = self.ty_table.get(returned)
        {
            self.narrow_type_guard(rec, callee, &args, bind, true, &mut out);
        }
        out
    }

    pub(crate) fn record_condition_alias(
        &mut self,
        rec: &mut Recorder,
        name: vn_core::Atom,
        condition: ExprId,
        bind: &BindResult,
    ) {
        if !self.can_extract_narrowings(condition) {
            return;
        }
        let Some(id) = bind
            .scopes
            .get(self.cursor.current_scope)
            .resolve(name, &bind.scopes)
        else {
            return;
        };
        if bind.arena.get(id).kind != vn_sem::symbol::SymbolKind::Const {
            return;
        }
        let alias = crate::checker::state::ConditionAlias {
            when_true: self.extract_narrowings(rec, condition, bind, true),
            when_false: self.extract_narrowings(rec, condition, bind, false),
        };
        self.narrow.aliases.insert(id, alias);
    }

    pub(crate) fn extract_narrowings(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        bind: &BindResult,
        is_true_branch: bool,
    ) -> Vec<(crate::checker::places::Place, Type)> {
        let arena = self.ast_arena;
        let mut narrowings = Vec::new();

        match &arena.expr(expr).kind {
            ExprKind::Unary {
                op: UnaryOp::Not,
                operand,
                ..
            } => {
                let operand = *operand;
                narrowings.extend(self.extract_narrowings(rec, operand, bind, !is_true_branch));
            }

            ExprKind::Paren { expression } => {
                let inner = *expression;
                narrowings.extend(self.extract_narrowings(rec, inner, bind, is_true_branch));
            }

            ExprKind::Identifier { name } => {
                if self.cursor.predicate_subjects.contains(name)
                    && let Some(place) = self.place_of(rec, expr, bind)
                    && self.infer_type(rec, expr, bind) == Type::Bool
                {
                    let literal = self.bool_literal(is_true_branch);
                    narrowings.push((place, literal));
                }
                let held = bind
                    .scopes
                    .get(self.cursor.current_scope)
                    .resolve(*name, &bind.scopes)
                    .and_then(|id| self.narrow.aliases.get(&id));
                if let Some(alias) = held {
                    let facts = if is_true_branch {
                        &alias.when_true
                    } else {
                        &alias.when_false
                    };
                    narrowings.extend(facts.iter().cloned());
                }
            }

            ExprKind::Binary { left, right, op } => {
                let (left, right, op) = (*left, *right, *op);
                self.narrow_null_comparison(
                    rec,
                    left,
                    right,
                    op,
                    bind,
                    is_true_branch,
                    &mut narrowings,
                );
                self.narrow_literal_comparison(
                    rec,
                    left,
                    right,
                    op,
                    bind,
                    is_true_branch,
                    &mut narrowings,
                );
            }

            ExprKind::Logical {
                left,
                right,
                op: vn_core::ast::operators::LogicalOp::And,
            } => {
                self.narrow_logical_and(rec, *left, *right, bind, is_true_branch, &mut narrowings);
            }

            ExprKind::Logical {
                left,
                right,
                op: vn_core::ast::operators::LogicalOp::Or,
            } => {
                self.narrow_logical_or(rec, *left, *right, bind, is_true_branch, &mut narrowings);
            }

            ExprKind::Is {
                expression,
                type_ann,
            } => {
                let (expression, type_ann) = (*expression, type_ann.clone());
                self.narrow_is(
                    rec,
                    expression,
                    type_ann,
                    bind,
                    is_true_branch,
                    &mut narrowings,
                );
            }

            ExprKind::Call { callee, args, .. } => {
                let (callee, args) = (*callee, args.clone());
                self.narrow_type_guard(rec, callee, &args, bind, is_true_branch, &mut narrowings);
            }

            ExprKind::Member { .. } => {
                let held = self.infer_type(rec, expr, bind);
                let truth = self.bool_literal(true);
                let falsity = self.bool_literal(false);
                let is_bool = held == Type::Bool
                    || held == truth
                    || held == falsity
                    || matches!(self.ty_table.get(held.0), TypeKind::Union(list)
                        if self.ty_table.get_list(list).iter().all(|id| Type::resolved(*id) == truth || Type::resolved(*id) == falsity));
                if is_bool {
                    let literal = self.bool_literal(is_true_branch);
                    self.narrow_to_literal(rec, expr, literal, true, bind, &mut narrowings);
                }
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
            | ExprKind::Missing
            | ExprKind::This
            | ExprKind::ImportMeta(_)
            | ExprKind::Super
            | ExprKind::Array { .. }
            | ExprKind::Object { .. }
            | ExprKind::Tuple { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Update { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::New { .. }
            | ExprKind::Function { .. }
            | ExprKind::Arrow { .. }
            | ExprKind::Sequence { .. }
            | ExprKind::Await { .. }
            | ExprKind::Yield { .. }
            | ExprKind::Spread { .. }
            | ExprKind::Pipeline { .. }
            | ExprKind::Range { .. }
            | ExprKind::NonNull { .. }
            | ExprKind::Try { .. }
            | ExprKind::As { .. }
            | ExprKind::Satisfies { .. }
            | ExprKind::ClassExpr { .. }
            | ExprKind::Match { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => {}
        }
        narrowings
    }
}
