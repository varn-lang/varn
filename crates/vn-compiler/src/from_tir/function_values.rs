use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use vn_tir::children::{child_exprs, stmt_bodies, stmt_exprs};
use vn_tir::{FnId, Resolution, SigId, TirArg, TirExpr, TirExprKind, TirModule, TirStmt};

#[derive(Default)]
pub(crate) struct FunctionValues {
    by_signature: FxHashMap<SigId, Vec<FnId>>,
}

impl FunctionValues {
    pub(crate) fn of(tir: &TirModule) -> Self {
        let named = tir
            .functions
            .iter()
            .enumerate()
            .map(|(id, function)| (function.name.as_ref(), FnId(id as u32)))
            .collect();
        let mut found = Search {
            tir,
            named,
            values: Self::default(),
        };
        found.stmts(&tir.top_level.body);
        for function in &tir.functions {
            found.stmts(&function.body);
        }
        for def in &tir.class_defs {
            found.stmts(&def.prelude);
            let statics = def.statics.iter().filter_map(|(_, init)| init.as_ref());
            let fields = def.field_defaults.iter().map(|(_, init)| init);
            statics.chain(fields).for_each(|init| found.expr(init));
        }
        found.values
    }

    pub(crate) fn of_signature(&self, sig: SigId) -> &[FnId] {
        self.by_signature.get(&sig).map_or(&[], Vec::as_slice)
    }
}

struct Search<'m> {
    tir: &'m TirModule,
    named: BTreeMap<&'m str, FnId>,
    values: FunctionValues,
}

impl Search<'_> {
    fn note(&mut self, func: FnId) {
        let Some(function) = self.tir.function(func) else {
            return;
        };
        let known = self.values.by_signature.entry(function.sig).or_default();
        if !known.contains(&func) {
            known.push(func);
        }
    }

    fn stmts(&mut self, stmts: &[TirStmt]) {
        for stmt in stmts {
            stmt_exprs(stmt).into_iter().for_each(|e| self.expr(e));
            stmt_bodies(stmt).into_iter().for_each(|b| self.stmts(b));
        }
    }

    fn expr(&mut self, e: &TirExpr) {
        if let TirExprKind::Closure { func, .. } = &e.kind {
            self.note(*func);
        }
        if let (TirExprKind::Var, Resolution::GlobalSlot(slot)) = (&e.kind, &e.res)
            && !self.tir.rebound_globals.contains(slot)
            && let Some(name) = self.tir.global_names.get(*slot as usize)
            && let Some(&func) = self.named.get(name.as_ref())
        {
            self.note(func);
        }
        if let TirExprKind::Seq { stmts, .. } = &e.kind {
            self.stmts(stmts);
        }
        if let (TirExprKind::Call { args, .. }, Resolution::DirectFn(_)) = (&e.kind, &e.res) {
            for arg in args {
                match arg {
                    TirArg::Expr(e) | TirArg::Spread(e) | TirArg::Named { value: e, .. } => {
                        self.expr(e)
                    }
                }
            }
            return;
        }
        child_exprs(e)
            .into_iter()
            .for_each(|child| self.expr(child));
    }
}
