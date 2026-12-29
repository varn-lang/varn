use super::recorder::Recorder;
use super::Checker;
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;

impl Checker<'_> {
    pub(super) fn check_early_reads(&mut self, rec: &mut Recorder, bind: &BindResult) {
        let mut reads = std::mem::take(&mut rec.early_reads);
        reads.sort_by_key(|(_, _, range)| range.start.offset);
        reads.dedup();
        for (symbol, assumed, range) in reads {
            let Some(settled) = rec.symbol_types.get(&symbol).copied() else {
                continue;
            };
            if range.start.offset >= bind.arena.get(symbol).offset
                || settled == assumed
                || assumed.is_unknown()
                || settled.is_error()
            {
                continue;
            }
            if self
                .diagnostics
                .iter()
                .any(|known| known.code == ErrorCode::UseBeforeDeclaration && known.range == range)
            {
                continue;
            }
            let name = bind.interner.resolve(bind.arena.get(symbol).name);
            let shown = settled.display(&self.ty_table, &bind.interner);
            self.emit(
                Diagnostic::error(
                    ErrorCode::TypeAnnotationRequired,
                    format!(
                        "'{name}' is read before its type is known: write its type where it is declared, '{shown}'"
                    ),
                )
                .with_range(range),
            );
        }
    }
}
