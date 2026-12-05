use tower_lsp_f::lsp_types::*;

use crate::features::semantic_tokens::Colored;

pub(super) fn encode_tokens<'a>(tokens: impl Iterator<Item = &'a Colored>) -> Vec<SemanticToken> {
    let mut line = 0;
    let mut col = 0;
    tokens
        .map(|token| {
            let delta_line = token.line - line;
            let delta_start = if delta_line == 0 {
                token.col - col
            } else {
                token.col
            };
            line = token.line;
            col = token.col;
            SemanticToken {
                delta_line,
                delta_start,
                length: token.len,
                token_type: token.kind,
                token_modifiers_bitset: token.modifiers,
            }
        })
        .collect()
}

pub(super) fn data_id(data: &[SemanticToken]) -> String {
    use rustc_hash::FxHasher;
    use std::hash::{Hash, Hasher};
    let mut h = FxHasher::default();
    h.write_usize(data.len());
    for t in data {
        t.delta_line.hash(&mut h);
        t.delta_start.hash(&mut h);
        t.length.hash(&mut h);
        t.token_type.hash(&mut h);
        t.token_modifiers_bitset.hash(&mut h);
    }
    format!("{:x}", h.finish())
}
