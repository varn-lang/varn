use super::Checker;
use super::{CursorState, GenericState, InferState, MemberState, NarrowState};
use std::sync::Arc;
use vn_core::ast::AstArena;

impl<'r> Checker<'r> {
    pub(crate) fn new(
        resolver: &'r dyn vn_sem::resolver::ImportResolver,
        ast_arena: &'r AstArena,
        source_file: Arc<str>,
        global_scope: vn_sem::scope::ScopeId,
        ty_table: Arc<vn_sem::types::CheckerTyTable>,
    ) -> Self {
        Checker {
            resolver,
            interrupt: Default::default(),
            ast_arena,
            diagnostics: vn_core::DiagnosticBag::new(),
            source_file,
            narrow: NarrowState::fresh(),
            infer: InferState::fresh(),
            members: MemberState::fresh(),
            generics: GenericState::fresh(),
            cursor: CursorState::fresh(global_scope),
            required_caps: std::collections::BTreeSet::new(),
            ty_table,
        }
    }
}
