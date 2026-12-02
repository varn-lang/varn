use crate::symbol::SymbolId;
use vn_core::ast::{ExprId, StmtId};
use vn_core::Atom;

#[derive(Clone)]
pub enum PendingEnrich {
    Var {
        sym_id: SymbolId,
        init: ExprId,
    },
    Fn {
        sym_id: SymbolId,
        body: StmtId,
        is_async: bool,
    },
    Method {
        class_name: Atom,
        key: Atom,
        body: StmtId,
        is_async: bool,
    },
    Getter {
        class_name: Atom,
        key: Atom,
        body: StmtId,
    },
    Setter {
        class_name: Atom,
        key: Atom,
        body: StmtId,
    },
}
