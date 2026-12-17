use super::patterns::walk_expr_children;
use rustc_hash::FxHashSet;
use vn_core::ast::destructure::{destructure_parts, is_destructuring_assign};
use vn_core::ast::{
    ArrowBody, AssignOp, AstArena, Decl, ExprId, ExprKind, ForInit, StmtId, StmtKind,
};
use vn_core::source::SourceRange;
use vn_core::Atom;

type Assigned = FxHashSet<Atom>;

pub(super) struct CtorFlow<'a> {
    arena: &'a AstArena,
    required: &'a FxHashSet<Atom>,
    pub(super) unassigned_at_exit: FxHashSet<Atom>,
    pub(super) early_reads: Vec<(Atom, SourceRange)>,
    pub(super) this_members: Vec<(Atom, SourceRange)>,
    pub(super) bare_receivers: Vec<SourceRange>,
    pub(super) early_escapes: Vec<SourceRange>,
    pub(super) member_states: Vec<(Atom, SourceRange, Assigned)>,
    pub(super) reassigned: Vec<(Atom, SourceRange)>,
}

impl<'a> CtorFlow<'a> {
    pub(super) fn new(arena: &'a AstArena, required: &'a FxHashSet<Atom>) -> Self {
        CtorFlow {
            arena,
            required,
            unassigned_at_exit: FxHashSet::default(),
            early_reads: Vec::new(),
            this_members: Vec::new(),
            bare_receivers: Vec::new(),
            early_escapes: Vec::new(),
            member_states: Vec::new(),
            reassigned: Vec::new(),
        }
    }

    pub(super) fn run_stmts(&mut self, stmts: &[StmtId]) {
        self.block(stmts, &mut Assigned::default());
    }

    pub(super) fn run_expr(&mut self, e: ExprId) {
        self.expr(e, &mut Assigned::default());
    }

    pub(super) fn run(&mut self, body: StmtId) {
        self.run_seeded(body, Assigned::default());
    }

    pub(super) fn run_seeded(&mut self, body: StmtId, mut assigned: Assigned) {
        if !self.stmt(body, &mut assigned) {
            self.exit(&assigned);
        }
    }

    fn exit(&mut self, assigned: &Assigned) {
        for field in self.required {
            if !assigned.contains(field) {
                self.unassigned_at_exit.insert(*field);
            }
        }
    }

    fn this_field(&self, e: ExprId) -> Option<Atom> {
        let ExprKind::Member {
            object,
            property,
            computed: false,
            ..
        } = &self.arena.expr(e).kind
        else {
            return None;
        };
        if !matches!(self.arena.expr(*object).kind, ExprKind::This) {
            return None;
        }
        match &self.arena.expr(*property).kind {
            ExprKind::Identifier { name } => Some(*name),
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
            | ExprKind::Super
            | ExprKind::ImportMeta(_)
            | ExprKind::Array { .. }
            | ExprKind::Object { .. }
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
            | ExprKind::MetaAccess { .. } => None,
        }
    }

    fn expr(&mut self, e: ExprId, assigned: &mut Assigned) {
        let arena = self.arena;
        if let Some(field) = self.this_field(e) {
            self.this_members.push((field, arena.expr(e).range));
            if self.required.contains(&field) && !assigned.contains(&field) {
                self.early_reads.push((field, arena.expr(e).range));
            }
            if !self.required.contains(&field) {
                self.member_states
                    .push((field, arena.expr(e).range, assigned.clone()));
            }
            return;
        }
        if matches!(arena.expr(e).kind, ExprKind::This | ExprKind::Super) {
            self.bare_receivers.push(arena.expr(e).range);
            if matches!(arena.expr(e).kind, ExprKind::This)
                && self.required.iter().any(|field| !assigned.contains(field))
            {
                self.early_escapes.push(arena.expr(e).range);
            }
            return;
        }
        match &arena.expr(e).kind {
            ExprKind::Assign { op, target, value } => {
                self.expr(*value, assigned);
                if is_destructuring_assign(arena, *op, *target) {
                    let parts = destructure_parts(arena, *target);
                    for read in parts.reads {
                        self.expr(read, assigned);
                    }
                    for leaf in parts.leaves {
                        match self.this_field(leaf) {
                            Some(field) => {
                                self.this_members.push((field, arena.expr(leaf).range));
                                if !assigned.insert(field) {
                                    self.reassigned.push((field, arena.expr(leaf).range));
                                }
                            }
                            None => self.expr(leaf, assigned),
                        }
                    }
                    return;
                }
                if matches!(op, AssignOp::Assign)
                    && let Some(field) = self.this_field(*target)
                {
                    self.this_members.push((field, arena.expr(*target).range));
                    if !assigned.insert(field) {
                        self.reassigned.push((field, arena.expr(*target).range));
                    }
                } else {
                    self.expr(*target, assigned);
                }
            }
            ExprKind::Arrow { body, .. } => {
                let mut inner = CtorFlow::new(arena, self.required);
                match body.as_ref() {
                    ArrowBody::Expr(expr) => inner.run_expr(*expr),
                    ArrowBody::Block(block) => inner.run(*block),
                }
                let reads_unassigned = inner
                    .this_members
                    .iter()
                    .any(|(field, _)| self.required.contains(field) && !assigned.contains(field));
                let leaks_this = !inner.bare_receivers.is_empty()
                    && self.required.iter().any(|field| !assigned.contains(field));
                if reads_unassigned || leaks_this {
                    self.early_escapes.push(arena.expr(e).range);
                }
            }
            ExprKind::Function { .. } => {}
            ExprKind::Conditional {
                test,
                consequent,
                alternate,
            } => {
                self.expr(*test, assigned);
                let mut then_branch = assigned.clone();
                self.expr(*consequent, &mut then_branch);
                let mut else_branch = assigned.clone();
                self.expr(*alternate, &mut else_branch);
                assigned.extend(then_branch.intersection(&else_branch).copied());
            }
            ExprKind::Logical { left, right, .. } => {
                self.expr(*left, assigned);
                self.expr(*right, &mut assigned.clone());
            }
            ExprKind::Match { .. } | ExprKind::Try { .. } | ExprKind::Pipeline { .. } => {
                let mut scratch = assigned.clone();
                walk_expr_children(e, arena, &mut |c| self.expr(c, &mut scratch));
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
            | ExprKind::ImportMeta(_)
            | ExprKind::Super
            | ExprKind::Array { .. }
            | ExprKind::Object { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Update { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Member { .. }
            | ExprKind::Call { .. }
            | ExprKind::New { .. }
            | ExprKind::Sequence { .. }
            | ExprKind::Paren { .. }
            | ExprKind::Await { .. }
            | ExprKind::Yield { .. }
            | ExprKind::Spread { .. }
            | ExprKind::Range { .. }
            | ExprKind::NonNull { .. }
            | ExprKind::As { .. }
            | ExprKind::Is { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => {
                walk_expr_children(e, arena, &mut |c| self.expr(c, assigned))
            }
        }
    }

    fn block(&mut self, stmts: &[StmtId], assigned: &mut Assigned) -> bool {
        for &s in stmts {
            if self.stmt(s, assigned) {
                return true;
            }
        }
        false
    }

    fn branch(&mut self, s: StmtId, from: &Assigned) -> (Assigned, bool) {
        let mut assigned = from.clone();
        let diverged = self.stmt(s, &mut assigned);
        (assigned, diverged)
    }

    fn join(into: &mut Assigned, arms: Vec<(Assigned, bool)>) -> bool {
        let mut live = arms.into_iter().filter(|(_, diverged)| !diverged);
        let Some((first, _)) = live.next() else {
            return true;
        };
        let merged = live.fold(first, |acc, (set, _)| {
            acc.intersection(&set).copied().collect()
        });
        into.extend(merged);
        false
    }

    fn stmt(&mut self, s: StmtId, assigned: &mut Assigned) -> bool {
        let arena = self.arena;
        match &arena.stmt(s).kind {
            StmtKind::Block { stmts } => self.block(stmts, assigned),
            StmtKind::Expr { expression } => {
                self.expr(*expression, assigned);
                false
            }
            StmtKind::Decl(decl) => {
                if let Decl::Variable(v) = decl.as_ref() {
                    for d in &v.declarators {
                        if let Some(init) = d.init {
                            self.expr(init, assigned);
                        }
                    }
                }
                false
            }
            StmtKind::Return { argument } => {
                if let Some(a) = argument {
                    self.expr(*a, assigned);
                }
                self.exit(assigned);
                true
            }
            StmtKind::Throw { argument } => {
                self.expr(*argument, assigned);
                true
            }
            StmtKind::Break | StmtKind::Continue => true,
            StmtKind::If {
                test,
                consequent,
                alternate,
            } => {
                self.expr(*test, assigned);
                let then_arm = self.branch(*consequent, assigned);
                let else_arm = match alternate {
                    Some(alt) => self.branch(*alt, assigned),
                    None => (assigned.clone(), false),
                };
                Self::join(assigned, vec![then_arm, else_arm])
            }
            StmtKind::While { test, body } | StmtKind::DoWhile { body, test } => {
                self.expr(*test, assigned);
                self.branch(*body, assigned);
                false
            }
            StmtKind::For {
                init,
                test,
                update,
                body,
            } => {
                match init.as_deref() {
                    Some(ForInit::Expr(e)) => self.expr(*e, assigned),
                    Some(ForInit::Var { declarators, .. }) => {
                        for d in declarators {
                            if let Some(e) = d.init {
                                self.expr(e, assigned);
                            }
                        }
                    }
                    None => {}
                }
                if let Some(t) = test {
                    self.expr(*t, assigned);
                }
                let (mut inner, _) = self.branch(*body, assigned);
                if let Some(u) = update {
                    self.expr(*u, &mut inner);
                }
                false
            }
            StmtKind::ForOf { right, body, .. } => {
                self.expr(*right, assigned);
                self.branch(*body, assigned);
                false
            }
            StmtKind::Try {
                block,
                catches,
                finally,
            } => {
                let mut arms = vec![self.branch(*block, assigned)];
                for clause in catches {
                    arms.push(self.branch(clause.body, assigned));
                }
                let mut diverged = Self::join(assigned, arms);
                if let Some(f) = finally
                    && self.stmt(*f, assigned)
                {
                    diverged = true;
                }
                diverged
            }
            StmtKind::Using { declarations, .. } => {
                for d in declarations {
                    if let Some(e) = d.init {
                        self.expr(e, assigned);
                    }
                }
                false
            }
            StmtKind::Empty | StmtKind::Error => false,
        }
    }
}
