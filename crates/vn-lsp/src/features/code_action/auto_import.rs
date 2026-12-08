use tower_lsp_f::lsp_types::{
    CodeAction, CodeActionKind, CodeActionResponse, Diagnostic, Position, Range, TextEdit,
};

use crate::document::DocumentState;
use crate::features::completion::autoimport::uri_to_specifier;
use crate::index::ProjectIndex;
use vn_sem::resolver::ImportResolver;

pub fn generate_auto_imports_action(
    state: &DocumentState,
    index: Option<&ProjectIndex>,
    resolver: &vn_pipeline::ModuleResolver,
    uri: &tower_lsp_f::lsp_types::Uri,
    diag: &Diagnostic,
) -> Vec<CodeActionResponse> {
    let mut actions = Vec::new();

    let missing_name = extract_undefined_symbol_name(diag_message_text(&diag.message));
    let sym_name = match missing_name {
        Some(n) => n.trim(),
        None => return actions,
    };

    if sym_name.is_empty() {
        return actions;
    }

    for module in resolver.library().std_module_ids() {
        if resolver.stdlib_exports(module).contains_key(sym_name)
            && let Some(action) = create_import_action(uri, diag, sym_name, module)
        {
            actions.push(action);
        }
    }

    if let Some(idx) = index {
        let defs = idx.definitions_of(sym_name);
        for entry in defs {
            if entry.uri.as_ref() != uri.as_str()
                && let Some(specifier) =
                    uri_to_specifier(resolver.library(), uri.as_str(), &entry.uri)
                && vn_core::ModuleKind::of(&specifier).is_none()
                && let Some(action) = create_import_action(uri, diag, sym_name, &specifier)
            {
                actions.push(action);
            }
        }
    }

    if actions.is_empty() {
        for s in state.symbols() {
            if s.is_from_stdlib()
                && s.name() == sym_name
                && let Some(origin) = &s.origin()
                && let Some(action) = create_import_action(uri, diag, sym_name, origin)
            {
                actions.push(action);
            }
        }
    }

    actions
}

fn diag_message_text(message: &tower_lsp_f::lsp_types::Message) -> &str {
    match message {
        tower_lsp_f::lsp_types::Message::String(s) => s,
        tower_lsp_f::lsp_types::Message::MarkupContent(m) => &m.value,
    }
}

fn extract_undefined_symbol_name(message: &str) -> Option<&str> {
    if let Some(rest) = message.split("undefined variable:").nth(1) {
        return Some(rest);
    }
    if let Some(rest) = message.split("cannot find name '").nth(1) {
        return rest.split('\'').next();
    }
    if let Some(rest) = message.split("undefined symbol '").nth(1) {
        return rest.split('\'').next();
    }
    None
}

fn create_import_action(
    uri: &tower_lsp_f::lsp_types::Uri,
    diag: &Diagnostic,
    sym_name: &str,
    module: &str,
) -> Option<CodeActionResponse> {
    let edit = TextEdit {
        range: Range {
            start: Position {
                line: 0,
                character: 0,
            },
            end: Position {
                line: 0,
                character: 0,
            },
        },
        new_text: format!("import {{ {sym_name} }} from \"{module}\"\n"),
    };

    Some(CodeActionResponse::CodeAction(CodeAction {
        title: format!("Import {{ {sym_name} }} from \"{module}\""),
        kind: Some(CodeActionKind::QuickFix),
        diagnostics: Some(vec![diag.clone()]),
        edit: Some(crate::features::workspace_edit::doc_edits(vec![(
            uri.clone(),
            vec![edit],
        )])),
        command: None,
        is_preferred: Some(true),
        disabled: None,
        tags: None,
        data: None,
    }))
}
