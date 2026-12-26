use crate::{TirExpr, TirExprKind, TirStmt};

fn arg_exprs(args: &[crate::TirArg]) -> impl Iterator<Item = &TirExpr> {
    args.iter().map(|a| match a {
        crate::TirArg::Expr(x)
        | crate::TirArg::Named { value: x, .. }
        | crate::TirArg::Spread(x) => x,
    })
}

pub fn child_exprs(e: &TirExpr) -> Vec<&TirExpr> {
    use TirExprKind::*;
    let mut out: Vec<&TirExpr> = Vec::new();
    match &e.kind {
        IntLit(_)
        | FloatLit(_)
        | BoolLit(_)
        | StrLit(_)
        | CharLit(_)
        | NullLit
        | TypeArgs(_)
        | Var
        | Closure { .. }
        | SuperField { .. }
        | DecimalLit(_)
        | BigIntLit(_) => {}
        RangeLit { start, end, .. } => {
            out.push(start);
            out.push(end);
        }
        ObjectRest { object, .. } => out.push(object),
        BindExtension { recv, .. } => out.push(recv),
        ExtensionCall { recv, args, .. } => {
            out.push(recv);
            out.extend(arg_exprs(args));
        }
        Binary { lhs, rhs, .. } => {
            out.push(lhs);
            out.push(rhs);
        }
        Unary { operand, .. } | Cast { operand } | Checked { operand, .. } | Length { operand } => {
            out.push(operand)
        }
        Field { object, .. } => out.push(object),
        Index { object, index } => {
            out.push(object);
            out.push(index);
        }
        Call { callee, args } => {
            out.push(callee);
            out.extend(arg_exprs(args));
        }
        MethodCall { recv, args, .. } => {
            out.push(recv);
            out.extend(arg_exprs(args));
        }
        Assign { target, value } => {
            out.push(target);
            out.push(value);
        }
        ArrayLit(els) => {
            for el in els {
                match el {
                    crate::TirArrayEl::Expr(x) | crate::TirArrayEl::Spread(x) => out.push(x),
                    crate::TirArrayEl::Hole => {}
                }
            }
        }
        TupleLit(xs) => out.extend(xs.iter()),
        ObjectLit { entries } => {
            for en in entries {
                match en {
                    crate::TirObjectEntry::Field { value, .. } => out.push(value),
                    crate::TirObjectEntry::Spread(x) => out.push(x),
                }
            }
        }
        Await { future } => out.push(future),
        Yield { value, .. } => out.extend(value.as_deref()),
        Discriminant { value }
        | VariantName { value }
        | VariantPayload { value, .. }
        | TypeTest { value, .. }
        | ShapeTest { value, .. } => out.push(value),
        DynamicTypeTest { value, class } => {
            out.push(value);
            out.push(class);
        }
        New { args, .. }
        | MakeVariant { args }
        | SuperCall { args }
        | SuperMethodCall { args, .. } => out.extend(arg_exprs(args)),
        Select {
            cond,
            then_val,
            else_val,
        } => {
            out.push(cond);
            out.push(then_val);
            out.push(else_val);
        }
        Seq { value, .. } => out.push(value),
    }
    out
}

pub fn stmt_bodies(s: &TirStmt) -> Vec<&[TirStmt]> {
    match s {
        TirStmt::If {
            then_body,
            else_body,
            ..
        } => vec![then_body, else_body],
        TirStmt::Loop { body, .. } => vec![body],
        TirStmt::Try {
            body, catch_body, ..
        } => vec![body, catch_body],
        TirStmt::Expr(_)
        | TirStmt::Throw(_)
        | TirStmt::Let { .. }
        | TirStmt::Return(_)
        | TirStmt::Break
        | TirStmt::Continue
        | TirStmt::NoMatch(_)
        | TirStmt::BuildClass(_) => Vec::new(),
    }
}

pub fn stmt_exprs(s: &TirStmt) -> Vec<&TirExpr> {
    match s {
        TirStmt::Expr(e) | TirStmt::Throw(e) => vec![e],
        TirStmt::Let { init, .. } => init.iter().collect(),
        TirStmt::Return(v) => v.iter().collect(),
        TirStmt::If { cond, .. } | TirStmt::Loop { cond, .. } => vec![cond],
        TirStmt::Break
        | TirStmt::Continue
        | TirStmt::NoMatch(_)
        | TirStmt::Try { .. }
        | TirStmt::BuildClass(_) => Vec::new(),
    }
}

pub fn seq_bodies(s: &TirStmt) -> Vec<&[TirStmt]> {
    let mut out = Vec::new();
    let mut stack = stmt_exprs(s);
    while let Some(e) = stack.pop() {
        if let TirExprKind::Seq { stmts, .. } = &e.kind {
            out.push(stmts.as_slice());
        }
        stack.extend(child_exprs(e));
    }
    out
}
