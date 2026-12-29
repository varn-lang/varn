mod card;
mod format;
mod imports;
mod intrinsics;
mod members;
mod symbols;

pub use intrinsics::{decorator_hover, keyword_hover};
pub use members::format_member_sig;
pub use symbols::{declared_hover, symbol_hover};

use tower_lsp_f::lsp_types::{Contents, Hover, MarkupContent, MarkupKind};
use vn_core::TokenKind;

use crate::document::{ChainResult, DocumentState};
use crate::query;
use card::HoverCard;
use vn_sem::symbol::SymbolKind;

pub fn build_hover(state: &DocumentState, line: u32, col: u32) -> Option<Hover> {
    if let Some(ctx) = query::import_path_at(&state.source, &state.tokens, line, col) {
        return imports::import_path_hover(&ctx.specifier, &state.uri);
    }

    let tok_any = state
        .tokens
        .iter()
        .enumerate()
        .find(|(_, t)| t.line == line && t.col <= col && col < t.col + t.length);
    let token_range = tok_any.map(|(_, t)| {
        use tower_lsp_f::lsp_types::{Position, Range};
        Range {
            start: Position {
                line: t.line,
                character: t.col,
            },
            end: Position {
                line: t.line,
                character: t.col + t.length,
            },
        }
    });

    if let Some((idx, tok)) = tok_any {
        if matches!(
            tok.kind,
            TokenKind::As | TokenKind::Import | TokenKind::Export
        ) {
            return None;
        }

        if tok.kind == TokenKind::This {
            if let Some((_, ty)) = state
                .db
                .resolve_at(vn_core::TokenKind::This.as_str(), tok.offset)
                && !state.db.is_unknown(&ty)
            {
                return Some(make_lang_hover(
                    format!("this: {}", state.ty_text(&ty)),
                    token_range,
                ));
            }
            return Some(make_lang_hover(
                vn_core::TokenKind::This.as_str().to_owned(),
                token_range,
            ));
        }

        let prev_is_at = idx
            .checked_sub(1)
            .and_then(|j| state.tokens.get(j))
            .map(|t| t.kind == TokenKind::At)
            .unwrap_or(false);
        if prev_is_at && let Some(h) = decorator_hover(state.lexeme(tok)) {
            return Some(with_range(h, token_range));
        }

        if let Some(declared) = state.declaration_at(tok) {
            return Some(with_range(declared_hover(state, &declared), token_range));
        }

        if let Some((variant, ty)) = state.payload_field_at(idx) {
            let owner = format!(
                "{}.{}",
                format::owner_name(&variant),
                variant.view(state).name()
            );
            let hover = HoverCard::new(format!("{}: {}", state.lexeme(tok), state.ty_text(&ty)))
                .kind(card::symbol_kind_label(SymbolKind::Property))
                .code_row("De", &owner)
                .into_hover();
            return Some(with_range(hover, token_range));
        }

        if let Some(mem_res) = state.db.member_resolutions.get(&tok.offset) {
            let sig = member_resolution_sig(state, mem_res);
            let doc = state
                .members_of_type(&mem_res.receiver_ty)
                .into_iter()
                .find(|m| m.name == mem_res.member_name)
                .and_then(|m| m.doc);
            return Some(make_member_hover(sig, doc.as_deref(), token_range));
        }
    }

    if let Some(res) = query::resolve_chain(state, line, col) {
        match res {
            ChainResult::Symbol(sym) => {
                return Some(with_range(symbol_hover(state, sym), token_range));
            }
            ChainResult::Member {
                member,
                parent_name,
            } => {
                let sig = format_member_sig(state, &parent_name, &member);
                return Some(make_member_hover(sig, member.doc.as_deref(), token_range));
            }
        }
    }

    if let Some(sym) = query::symbol_at(state, line, col) {
        return Some(with_range(symbol_hover(state, sym), token_range));
    }

    if let Some((parent_name, member)) = query::member_at(state, line, col) {
        let sig = format_member_sig(state, &parent_name, &member);
        return Some(make_member_hover(sig, member.doc.as_deref(), token_range));
    }

    if let Some((idx, _)) = tok_any
        && let Some(sig) =
            crate::features::semantic_tokens::context::parameter_signature(state, idx)
    {
        return Some(with_range(
            HoverCard::new(format!("let {sig}"))
                .kind(card::symbol_kind_label(SymbolKind::Parameter))
                .into_hover(),
            token_range,
        ));
    }

    if let Some(param) = query::param_at(state, line, col) {
        let sig = if param.is_type_param {
            format!("type {}", param.name)
        } else if param.type_str.is_empty() {
            param.name.clone()
        } else {
            format!("{}: {}", param.name, param.type_str)
        };
        return Some(make_lang_hover(sig, token_range));
    }

    if let Some((_, tok)) = tok_any
        && let Some(h) = keyword_hover(tok.kind)
    {
        return Some(with_range(h, token_range));
    }

    None
}

pub(crate) fn make_lang_hover(
    value: String,
    range: Option<tower_lsp_f::lsp_types::Range>,
) -> Hover {
    Hover {
        contents: Contents::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: format!("```vn\n{value}\n```"),
        }),
        range,
    }
}

fn make_member_hover(
    sig: members::MemberSig,
    doc: Option<&str>,
    range: Option<tower_lsp_f::lsp_types::Range>,
) -> Hover {
    let mut hover = HoverCard::new(sig.signature)
        .kind(sig.kind)
        .code_row("De", &sig.owner)
        .doc(doc)
        .into_hover();
    hover.range = range;
    hover
}

fn with_range(mut hover: Hover, range: Option<tower_lsp_f::lsp_types::Range>) -> Hover {
    if hover.range.is_none() {
        hover.range = range;
    }
    hover
}

fn member_resolution_sig(
    state: &DocumentState,
    res: &vn_sem::semantic_info::MemberResolution,
) -> members::MemberSig {
    use vn_sem::semantic_info::ResolvedMemberKind as R;
    let owner = state.ty_text(&res.receiver_ty);
    let name = &res.member_name;
    let ty = state.ty_text(&res.member_ty);
    let callable = || match state.db.fn_shape(&res.member_ty) {
        Some(ft) => format!(
            "function {name}({}): {}",
            format_fn_params(state, &ft.params),
            state.db.id_text(ft.return_type)
        ),
        None => format!("{name}: {ty}"),
    };
    let signature = match res.member_kind {
        R::EnumMember => name.to_string(),
        R::Method | R::StaticMethod | R::ExtensionMethod => callable(),
        R::StaticProperty | R::ExtensionProperty | R::Getter | R::Property => {
            format!("{name}: {ty}")
        }
        R::Setter => format!(
            "set {name}({})",
            format_member_params(state, &res.member_ty)
        ),
        R::Constructor => format!(
            "constructor {owner}({})",
            format_member_params(state, &res.member_ty)
        ),
        R::NestedType(k) => format!("{} {name}", k.label()),
    };
    members::MemberSig {
        kind: card::member_kind_label(res.member_kind, false),
        owner,
        signature,
    }
}

fn format_fn_params(state: &DocumentState, params: &[vn_sem::types::FunctionParam]) -> String {
    params
        .iter()
        .map(|p| {
            let ty = state.db.id_text(p.ty);
            match &p.name {
                Some(name) => format!("{name}: {ty}"),
                None => ty,
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_member_params(state: &DocumentState, ty: &vn_sem::types::Type) -> String {
    state
        .db
        .fn_shape(ty)
        .map(|ft| format_fn_params(state, &ft.params))
        .unwrap_or_default()
}
