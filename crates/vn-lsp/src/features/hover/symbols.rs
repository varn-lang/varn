use tower_lsp_f::lsp_types::Hover;

use crate::document::{Declared, DocumentState, SymbolView};

use super::card::{symbol_kind_label, HoverCard, STRUCT_LABEL};
use super::format::{format_signature, format_variant};

const STANDARD_LIBRARY: &str = "biblioteca estándar";

pub fn declared_hover(state: &DocumentState, declared: &Declared) -> Hover {
    let sym = declared.view(state);
    let signature = match declared.payload(state) {
        Some(payload) => format_variant(state, declared, &payload),
        None => format_signature(state, sym),
    };
    let owner = declared.scope().unwrap_or_default();
    let card = HoverCard::new(signature)
        .kind(kind_label(state, sym))
        .code_row("De", owner);
    finish(card, sym)
}

pub fn symbol_hover(state: &DocumentState, sym: SymbolView<'_>) -> Hover {
    let card = HoverCard::new(format_signature(state, sym)).kind(kind_label(state, sym));
    finish(card, sym)
}

fn kind_label(state: &DocumentState, sym: SymbolView<'_>) -> &'static str {
    if state.is_struct(sym) {
        STRUCT_LABEL
    } else {
        symbol_kind_label(sym.kind())
    }
}

fn finish(card: HoverCard, sym: SymbolView<'_>) -> Hover {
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
