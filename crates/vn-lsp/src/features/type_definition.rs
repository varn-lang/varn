use crate::document::DocumentState;
use crate::features::definition::definition_of;
use tower_lsp_f::lsp_types::Definition;
use vn_pipeline::Session;

pub fn build_goto_type_definition(
    state: &DocumentState,
    session: &Session,
    line: u32,
    col: u32,
) -> Option<Definition> {
    definition_of(state.type_places_at(session, line, col))
}
