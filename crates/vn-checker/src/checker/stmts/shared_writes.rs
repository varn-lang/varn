use super::super::Checker;
use crate::checker::recorder::Recorder;
use rustc_hash::FxHashSet;
use vn_sem::bind::BindResult;
use vn_sem::symbol::SymbolId;

impl<'r> Checker<'r> {
    pub(crate) fn forget_after_call(&mut self, rec: &Recorder, bind: &BindResult) {
        self.forget_shared(rec, &bind.shared_writes.by_closures, bind);
        self.forget_all_members();
    }

    pub(crate) fn forget_after_suspension(&mut self, rec: &Recorder, bind: &BindResult) {
        self.forget_shared(rec, &bind.shared_writes.on_captured, bind);
        self.forget_all_members();
    }

    fn forget_shared(&mut self, rec: &Recorder, shared: &FxHashSet<SymbolId>, bind: &BindResult) {
        let held = self.narrow.narrowed.keys();
        let aliased = self
            .narrow
            .aliases
            .values()
            .flat_map(|alias| alias.when_true.iter().chain(&alias.when_false))
            .map(|(place, _)| place);
        let mut lost: Vec<SymbolId> = held
            .chain(aliased)
            .filter_map(|place| place.root)
            .filter(|root| shared.contains(root))
            .collect();
        lost.sort_unstable();
        lost.dedup();
        for symbol in lost {
            self.forget_symbol(rec, symbol, bind);
        }
    }
}
