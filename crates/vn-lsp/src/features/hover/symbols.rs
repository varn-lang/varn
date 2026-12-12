use tower_lsp_f::lsp_types::Hover;

use crate::document::{DocumentState, SymbolView};

use super::card::{symbol_kind_label, HoverCard};
use super::format::format_signature;

const STANDARD_LIBRARY: &str = "biblioteca estándar";

pub fn symbol_hover(state: &DocumentState, sym: SymbolView<'_>) -> Hover {
    let card = HoverCard::new(format_signature(state, sym)).kind(symbol_kind_label(sym.kind()));
    let card = match sym.origin() {
        Some(origin) => card.code_row("Origen", origin),
        None if sym.is_from_stdlib() => card.row("Origen", STANDARD_LIBRARY.to_owned()),
        None => card,
    };
    let throws = sym
        .throws()
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ");
    card.row("Lanza", throws).doc(sym.doc()).into_hover()
}
