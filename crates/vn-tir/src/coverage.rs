use std::sync::Arc;

use crate::node::{TirArrayEl, TirExpr, TirExprKind, TirObjectEntry, TirStmt};
use crate::resolution::Resolution;
use crate::ty::{BackendTy, DynReason};
use crate::{TirFunction, TirModule};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loss {
    pub function: Arc<str>,
    pub at: Option<u32>,
    pub reason: &'static str,
    pub by_name: bool,
}

#[derive(Debug, Default, Clone)]
pub struct Coverage {
    pub nodes: u32,
    pub losses: Vec<Loss>,
    function: Arc<str>,

    dynamics: [u32; REASON_COUNT],
    by_name: [u32; REASON_COUNT],
    slots: [u32; REASON_COUNT],
    pub static_dispatch: u32,
    pub name_dispatch: u32,
}

fn reason_index(r: DynReason) -> usize {
    match r {
        DynReason::HostBoundary => 0,
        DynReason::Union(_) => 1,
        DynReason::IndexSignature => 2,
        DynReason::Declared | DynReason::Opaque => 3,
        DynReason::Boxed => 4,
        DynReason::Runtime => 5,
        DynReason::Generic | DynReason::Param(_) => 6,
        DynReason::Interface(_) => 7,
        DynReason::CoreMember => 8,
        DynReason::Spread => 9,
    }
}

const REASON_COUNT: usize = 10;

const REASON_LABELS: [&str; REASON_COUNT] = [
    "host boundary",
    "union",
    "index signature",
    "declared",
    "boxed",
    "runtime",
    "type parameter",
    "interface",
    "core member",
    "spread",
];

impl Coverage {
    pub fn of(m: &TirModule) -> Coverage {
        let mut c = Coverage::default();
        c.walk_function(&m.top_level);
        let top_level = c.function.clone();
        for f in &m.functions {
            c.walk_function(f);
        }
        c.function = top_level;
        for ty in &m.globals {
            c.slot(*ty);
        }
        for class in &m.classes {
            c.function = class.name.clone();
            for field in &class.fields {
                c.slot(field.ty);
            }
            for entry in &class.statics {
                c.slot(entry.ty);
            }
        }
        c.losses.sort();
        c.losses.dedup();
        c
    }

    fn lose(&mut self, at: Option<u32>, why: DynReason, by_name: bool) {
        self.losses.push(Loss {
            function: self.function.clone(),
            at,
            reason: REASON_LABELS[reason_index(why)],
            by_name,
        });
    }

    pub fn static_ratio(&self) -> f64 {
        let total = self.static_dispatch + self.name_dispatch;
        if total == 0 {
            return 1.0;
        }
        self.static_dispatch as f64 / total as f64
    }

    pub fn report(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!(
            "nodes {}   static {}   by name {}   static {:.0}%\n",
            self.nodes,
            self.static_dispatch,
            self.name_dispatch,
            self.static_ratio() * 100.0
        ));
        for (bucket, label) in REASON_LABELS.iter().enumerate() {
            let d = self.dynamics[bucket];
            let n = self.by_name[bucket];
            let declared = self.slots[bucket];
            if d > 0 || n > 0 || declared > 0 {
                s.push_str(&format!(
                    "  {label:<18} dynamic {d:>5}   by name {n:>5}   slots {declared:>5}\n"
                ));
            }
        }
        s
    }

    fn slot(&mut self, ty: BackendTy) {
        if let BackendTy::Dynamic(r) = ty {
            self.slots[reason_index(r)] += 1;
            self.lose(None, r, false);
        }
    }

    fn walk_function(&mut self, f: &TirFunction) {
        self.function = f.name.clone();
        for (index, ty) in f.params.iter().enumerate() {
            if f.type_args_param != Some(index as u32) {
                self.slot(*ty);
            }
        }
        for ty in &f.locals {
            self.slot(*ty);
        }
        self.slot(f.return_ty);
        for s in &f.body {
            self.walk_stmt(s);
        }
    }

    fn walk_stmt(&mut self, s: &TirStmt) {
        match s {
            TirStmt::Expr(e) => self.walk_expr(e),
            TirStmt::Let { init, .. } => {
                if let Some(e) = init {
                    self.walk_expr(e);
                }
            }
            TirStmt::Return(v) => {
                if let Some(e) = v {
                    self.walk_expr(e);
                }
            }
            TirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                self.walk_expr(cond);
                for s in then_body.iter().chain(else_body) {
                    self.walk_stmt(s);
                }
            }
            TirStmt::Loop { cond, body } => {
                self.walk_expr(cond);
                for s in body {
                    self.walk_stmt(s);
                }
            }
            TirStmt::Try {
                body, catch_body, ..
            } => {
                for s in body.iter().chain(catch_body) {
                    self.walk_stmt(s);
                }
            }
            TirStmt::Break => {}
            TirStmt::Continue => {}
            TirStmt::BuildClass(_) => {}
            TirStmt::NoMatch(_) => {}
            TirStmt::Throw(e) => self.walk_expr(e),
        }
    }

    fn walk_expr(&mut self, e: &TirExpr) {
        self.nodes += 1;

        if let BackendTy::Dynamic(r) = e.ty
            && !matches!(e.kind, TirExprKind::TypeArgs(_))
        {
            self.dynamics[reason_index(r)] += 1;
            self.lose(Some(e.span.start), r, false);
        }

        match &e.res {
            Resolution::None => {}
            Resolution::ByName { why, .. } => {
                self.name_dispatch += 1;
                self.by_name[reason_index(*why)] += 1;
                self.lose(Some(e.span.start), *why, true);
            }
            Resolution::Local(_)
            | Resolution::Param(_)
            | Resolution::Upvalue(_)
            | Resolution::GlobalSlot(_)
            | Resolution::NativeGlobal(_)
            | Resolution::ModuleSlot { .. }
            | Resolution::FieldSlot(_)
            | Resolution::StaticField(_)
            | Resolution::InterfaceMember(_)
            | Resolution::RecordSlot(_)
            | Resolution::VtableSlot(_)
            | Resolution::DirectFn(_)
            | Resolution::Intrinsic(_)
            | Resolution::NativeOp(_)
            | Resolution::NativeDecode { .. }
            | Resolution::EnumVariant { .. } => self.static_dispatch += 1,
        }

        match &e.kind {
            TirExprKind::Binary { lhs, rhs, .. } => {
                self.walk_expr(lhs);
                self.walk_expr(rhs);
            }
            TirExprKind::Unary { operand, .. }
            | TirExprKind::Cast { operand }
            | TirExprKind::Checked { operand, .. } => self.walk_expr(operand),
            TirExprKind::Field { object, .. } => self.walk_expr(object),
            TirExprKind::Index { object, index } => {
                self.walk_expr(object);
                self.walk_expr(index);
            }
            TirExprKind::Call { callee, args } => {
                self.walk_expr(callee);
                for a in args {
                    self.walk_expr(a.value());
                }
            }
            TirExprKind::MethodCall { recv, args, .. } => {
                self.walk_expr(recv);
                for a in args {
                    self.walk_expr(a.value());
                }
            }
            TirExprKind::Assign { target, value } => {
                self.walk_expr(target);
                self.walk_expr(value);
            }
            TirExprKind::TupleLit(xs) => {
                for x in xs {
                    self.walk_expr(x);
                }
            }
            TirExprKind::ArrayLit(els) => {
                for el in els {
                    match el {
                        TirArrayEl::Expr(x) | TirArrayEl::Spread(x) => self.walk_expr(x),
                        TirArrayEl::Hole => {}
                    }
                }
            }
            TirExprKind::ObjectLit { entries } => {
                for entry in entries {
                    match entry {
                        TirObjectEntry::Field { value, .. } | TirObjectEntry::Spread(value) => {
                            self.walk_expr(value)
                        }
                    }
                }
            }
            TirExprKind::New { args, .. } | TirExprKind::MakeVariant { args } => {
                for a in args {
                    self.walk_expr(a.value());
                }
            }
            TirExprKind::Await { future } => self.walk_expr(future),
            TirExprKind::Yield { value, .. } => {
                if let Some(v) = value {
                    self.walk_expr(v);
                }
            }
            TirExprKind::Discriminant { value }
            | TirExprKind::VariantName { value }
            | TirExprKind::VariantPayload { value, .. }
            | TirExprKind::TypeTest { value, .. }
            | TirExprKind::ShapeTest { value, .. } => self.walk_expr(value),
            TirExprKind::DynamicTypeTest { value, class } => {
                self.walk_expr(value);
                self.walk_expr(class);
            }
            TirExprKind::Select {
                cond,
                then_val,
                else_val,
            } => {
                self.walk_expr(cond);
                self.walk_expr(then_val);
                self.walk_expr(else_val);
            }
            TirExprKind::Seq { stmts, value } => {
                for s in stmts {
                    self.walk_stmt(s);
                }
                self.walk_expr(value);
            }
            TirExprKind::ObjectKeys { operand } | TirExprKind::Length { operand } => {
                self.walk_expr(operand)
            }
            TirExprKind::SuperCall { args } | TirExprKind::SuperMethodCall { args, .. } => {
                for a in args {
                    self.walk_expr(a.value());
                }
            }
            TirExprKind::SuperField { .. } => {}
            TirExprKind::RangeLit { start, end, .. } => {
                self.walk_expr(start);
                self.walk_expr(end);
            }
            TirExprKind::DecimalLit(_) | TirExprKind::BigIntLit(_) => {}
            TirExprKind::ObjectRest { object, .. } => self.walk_expr(object),
            TirExprKind::BindExtension { recv, .. } => self.walk_expr(recv),
            TirExprKind::ExtensionCall { recv, args, .. } => {
                self.walk_expr(recv);
                for a in args {
                    self.walk_expr(a.value());
                }
            }
            TirExprKind::IntLit(_)
            | TirExprKind::FloatLit(_)
            | TirExprKind::BoolLit(_)
            | TirExprKind::StrLit(_)
            | TirExprKind::CharLit(_)
            | TirExprKind::NullLit
            | TirExprKind::Closure { .. }
            | TirExprKind::TypeArgs(_)
            | TirExprKind::Var => {}
        }
    }
}
