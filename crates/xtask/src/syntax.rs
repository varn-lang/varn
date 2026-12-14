use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use vn_core::{ContextualKeyword, TokenKind};

const LEXER_PROBE_FILE: &str = "syntax-probe.vn";

fn keywords() -> BTreeSet<&'static str> {
    TokenKind::KEYWORDS.iter().map(|(_, text)| *text).collect()
}

fn contextual_keywords() -> BTreeSet<&'static str> {
    ContextualKeyword::ALL.iter().map(|kw| kw.name()).collect()
}

fn operators() -> BTreeSet<&'static str> {
    TokenKind::PUNCTUATION
        .iter()
        .map(|(_, text)| *text)
        .collect()
}

fn lexed_kinds(text: &str) -> Vec<TokenKind> {
    let probe = format!("a {text} b");
    let (tokens, _, _, _) = vn_lexer::scan(&probe, LEXER_PROBE_FILE);
    tokens.iter().map(|token| token.kind).collect()
}

fn lexer_disagreements() -> Vec<String> {
    TokenKind::KEYWORDS
        .iter()
        .chain(TokenKind::PUNCTUATION.iter())
        .filter_map(|(kind, text)| {
            let lexed = lexed_kinds(text);
            let produced = lexed.iter().filter(|k| *k == kind).count();
            (produced != 1).then(|| {
                format!("`{text}` es {kind:?} en la tabla pero el lexer produce {lexed:?}")
            })
        })
        .collect()
}

fn table() -> Value {
    json!({
        "keywords": keywords(),
        "contextual_keywords": contextual_keywords(),
        "operators": operators(),
    })
}

fn rendered() -> Result<String, String> {
    let mut text = serde_json::to_string_pretty(&table()).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

fn output_path(workspace_root: &Path) -> PathBuf {
    workspace_root.join("syntax").join("tokens.json")
}

pub fn run(workspace_root: &Path, args: &[String]) -> Result<(), String> {
    let check = match args {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => return Err("uso: cargo xtask syntax [--check]".to_string()),
    };
    let disagreements = lexer_disagreements();
    if !disagreements.is_empty() {
        return Err(disagreements.join("\n"));
    }
    let path = output_path(workspace_root);
    let expected = rendered()?;
    if check {
        let current = std::fs::read_to_string(&path)
            .map_err(|e| format!("no se puede leer {}: {e}", path.display()))?;
        if current != expected {
            return Err(format!(
                "{} esta desactualizado: ejecuta `cargo xtask syntax`",
                path.display()
            ));
        }
        return Ok(());
    }
    let dir = path.parent().ok_or("ruta sin directorio")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(&path, expected).map_err(|e| e.to_string())
}
