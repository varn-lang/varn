use super::Checker;
use super::{GenericState, InferState, MemberState, NarrowState};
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
            ast_arena,
            current_scope: global_scope,
            diagnostics: vn_core::DiagnosticBag::new(),
            source_file,
            expected_return_type: None,
            narrow: NarrowState::fresh(),
            infer: InferState::fresh(),
            members: MemberState::fresh(),
            generics: GenericState::fresh(),
            current_class: None,
            extension_self: None,
            owner_lookup_depth: 0,
            is_assignment_target: false,
            super_reachable: false,
            callee_position: false,
            in_pipeline_rhs: false,
            pipeline_value_type: None,
            expected_type: None,
            expected_pending: false,
            expected_owner: None,
            expected_forwarded: Vec::new(),
            yielded_types: None,
            declared_yield: None,
            loop_depth: 0,
            statement_position: None,
            switch_depth: 0,
            loop_labels: Vec::new(),
            in_function: false,
            in_async: true,
            pure_scope: None,
            enclosing_caps: None,
            required_caps: std::collections::BTreeSet::new(),
            ty_table,
        }
    }
}
