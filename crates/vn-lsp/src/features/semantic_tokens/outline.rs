use vn_core::TokenKind;
use vn_sem::symbol::SymbolId;

use super::classify::declared_tt;
use super::context::TokenContext;
use super::modifiers::DeclarationIndex;
use super::{TT_METHOD, TT_PROPERTY};
use crate::document::{DocumentState, TokenRecord};
use crate::pipeline::Depth;

pub fn guess(
    state: &DocumentState,
    declarations: &DeclarationIndex,
    tok: &TokenRecord,
    context: &TokenContext,
) -> Option<u32> {
    if state.depth == Depth::Checked || tok.kind != TokenKind::Identifier {
        return None;
    }
    if context.prev_is_dot {
        return Some(if context.next_is_lparen {
            TT_METHOD
        } else {
            TT_PROPERTY
        });
    }
    let id = reference(state, declarations, tok, false)?;
    Some(declared_tt(state, state.db.bind.arena.get(id)))
}

pub fn reference(
    state: &DocumentState,
    declarations: &DeclarationIndex,
    tok: &TokenRecord,
    after_dot: bool,
) -> Option<SymbolId> {
    if state.depth == Depth::Checked || tok.kind != TokenKind::Identifier || after_dot {
        return None;
    }
    let name = state.db.bind.interner.get(state.lexeme(tok))?;
    declarations.nearest_before(name, tok.offset)
}
