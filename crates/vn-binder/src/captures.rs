use rustc_hash::FxHashSet;
use vn_core::ast::destructure::{destructure_parts, is_destructuring_assign};
use vn_core::ast::{AssignOp, ExprId, ExprKind};
use vn_core::Atom;
use vn_sem::bind::SharedWrites;
use vn_sem::scope::{ScopeId, ScopeKind};
use vn_sem::symbol::SymbolId;

use super::Binder;

pub(crate) struct NameUse {
    name: Atom,
    scope: ScopeId,
    writes: bool,
}

impl Binder<'_> {
    pub(crate) fn note_read(&mut self, name: Atom) {
        self.note_use(name, false);
    }

    pub(crate) fn note_assignment(&mut self, op: AssignOp, target: ExprId) {
        let leaves = if is_destructuring_assign(self.ast_arena, op, target) {
            destructure_parts(self.ast_arena, target).leaves
        } else {
            vec![target]
        };
        for leaf in leaves {
            self.note_write(leaf);
        }
    }

    pub(crate) fn note_write(&mut self, target: ExprId) {
        if let ExprKind::Identifier { name } = &self.ast_arena.expr(target).kind {
            self.note_use(*name, true);
        }
    }

    fn note_use(&mut self, name: Atom, writes: bool) {
        self.name_uses.push(NameUse {
            name,
            scope: self.current,
            writes,
        });
    }

    pub(crate) fn shared_writes(&self) -> SharedWrites {
        let mut by_closures = FxHashSet::default();
        let mut written = FxHashSet::default();
        let mut captured = FxHashSet::default();
        for used in &self.name_uses {
            let Some((symbol, from_closure)) = self.reach(used) else {
                continue;
            };
            if used.writes {
                written.insert(symbol);
            }
            if from_closure {
                captured.insert(symbol);
            }
            if used.writes && from_closure {
                by_closures.insert(symbol);
            }
        }
        SharedWrites {
            by_closures,
            on_captured: written.intersection(&captured).copied().collect(),
        }
    }

    fn reach(&self, used: &NameUse) -> Option<(SymbolId, bool)> {
        let mut at = used.scope;
        let mut from_closure = false;
        loop {
            let scope = self.scopes.get(at);
            if let Some(symbol) = scope.lookup(used.name) {
                return Some((symbol, from_closure));
            }
            from_closure |= matches!(scope.kind, ScopeKind::Function | ScopeKind::Class);
            at = scope.parent?;
        }
    }
}
