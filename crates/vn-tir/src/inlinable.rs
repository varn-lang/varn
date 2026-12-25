use crate::children::child_exprs;
use crate::{Resolution, TirExpr, TirExprKind, TirFunction, TirStmt, TirUnOp};

pub const NODE_BUDGET: usize = 96;

pub const PACKAGE_NODE_BUDGET: usize = 4 * NODE_BUDGET;

pub fn absent_param(cond: &TirExpr) -> Option<u32> {
    let TirExprKind::Unary {
        op: TirUnOp::IsNull,
        operand,
    } = &cond.kind
    else {
        return None;
    };
    if let TirExpr {
        kind: TirExprKind::Var,
        res: Resolution::Param(i),
        ..
    } = operand.as_ref()
    {
        return Some(*i);
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CallSite {
    Called,
    Awaited,
}

impl CallSite {
    pub fn natural(tf: &TirFunction) -> Self {
        if tf.is_async {
            CallSite::Awaited
        } else {
            CallSite::Called
        }
    }

    pub fn runs_in_place(self, tf: &TirFunction) -> bool {
        self == CallSite::natural(tf)
    }
}

struct Census {
    nodes: usize,
    inlinable: bool,
    upvalues_allowed: bool,
}

impl Census {
    fn stmts(&mut self, stmts: &[TirStmt]) {
        for stmt in stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &TirStmt) {
        self.nodes += 1;
        match stmt {
            TirStmt::Expr(e) | TirStmt::Throw(e) => self.expr(e),
            TirStmt::Let { init, .. } => init.iter().for_each(|e| self.expr(e)),
            TirStmt::Return(value) => value.iter().for_each(|e| self.expr(e)),
            TirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                self.inlinable &= absent_param(cond).is_none();
                self.expr(cond);
                self.stmts(then_body);
                self.stmts(else_body);
            }
            TirStmt::Loop { cond, body } => {
                self.expr(cond);
                self.stmts(body);
            }
            TirStmt::Break | TirStmt::Continue | TirStmt::NoMatch(_) => {}
            TirStmt::Try { .. } | TirStmt::BuildClass(_) => self.inlinable = false,
        }
    }

    fn expr(&mut self, e: &TirExpr) {
        self.nodes += 1;
        match &e.kind {
            TirExprKind::Closure { .. }
            | TirExprKind::Yield { .. }
            | TirExprKind::SuperCall { .. }
            | TirExprKind::SuperMethodCall { .. }
            | TirExprKind::SuperField { .. } => self.inlinable = false,
            TirExprKind::Var => {
                self.inlinable &= self.upvalues_allowed || !matches!(e.res, Resolution::Upvalue(_));
            }
            TirExprKind::Seq { stmts, .. } => self.stmts(stmts),
            TirExprKind::IntLit(_)
            | TirExprKind::FloatLit(_)
            | TirExprKind::BoolLit(_)
            | TirExprKind::StrLit(_)
            | TirExprKind::CharLit(_)
            | TirExprKind::NullLit
            | TirExprKind::TypeArgs(_)
            | TirExprKind::Binary { .. }
            | TirExprKind::Unary { .. }
            | TirExprKind::Field { .. }
            | TirExprKind::Index { .. }
            | TirExprKind::Call { .. }
            | TirExprKind::MethodCall { .. }
            | TirExprKind::Assign { .. }
            | TirExprKind::ArrayLit(_)
            | TirExprKind::TupleLit(_)
            | TirExprKind::ObjectLit { .. }
            | TirExprKind::Discriminant { .. }
            | TirExprKind::VariantName { .. }
            | TirExprKind::VariantPayload { .. }
            | TirExprKind::TypeTest { .. }
            | TirExprKind::DynamicTypeTest { .. }
            | TirExprKind::ShapeTest { .. }
            | TirExprKind::Cast { .. }
            | TirExprKind::Checked { .. }
            | TirExprKind::New { .. }
            | TirExprKind::MakeVariant { .. }
            | TirExprKind::Select { .. }
            | TirExprKind::RangeLit { .. }
            | TirExprKind::ObjectRest { .. }
            | TirExprKind::ExtensionCall { .. }
            | TirExprKind::BindExtension { .. }
            | TirExprKind::Length { .. }
            | TirExprKind::DecimalLit(_)
            | TirExprKind::BigIntLit(_)
            | TirExprKind::Await { .. } => {}
        }
        for child in child_exprs(e) {
            self.expr(child);
        }
    }
}

pub fn node_count(tf: &TirFunction) -> usize {
    let mut census = Census {
        nodes: 0,
        inlinable: true,
        upvalues_allowed: false,
    };
    census.stmts(&tf.body);
    census.nodes
}

pub fn body_inlinable(tf: &TirFunction, site: CallSite, force: bool) -> bool {
    inlinable_with(tf, site, force, false)
}

pub fn closure_body_inlinable(tf: &TirFunction, site: CallSite) -> bool {
    inlinable_with(tf, site, false, true)
}

fn inlinable_with(
    tf: &TirFunction,
    site: CallSite,
    force: bool,
    upvalues_allowed: bool,
) -> bool {
    if !site.runs_in_place(tf) || tf.is_generator || tf.has_rest {
        return false;
    }
    let mut census = Census {
        nodes: 0,
        inlinable: true,
        upvalues_allowed,
    };
    census.stmts(&tf.body);
    census.inlinable && (force || census.nodes <= NODE_BUDGET)
}
