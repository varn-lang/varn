use std::sync::{Arc, Mutex, MutexGuard};

use rustc_hash::FxHashMap;
use tower_lsp_f::lsp_types::{SemanticToken, SemanticTokensEdit};

use crate::features::semantic_tokens::{carry, Painted};

struct Shown {
    painted: Arc<Painted>,
    sent: Option<(String, Vec<SemanticToken>)>,
}

#[derive(Default)]
pub struct Highlights {
    files: Mutex<FxHashMap<String, Shown>>,
}

impl Highlights {
    fn files(&self) -> MutexGuard<'_, FxHashMap<String, Shown>> {
        self.files.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn carried(&self, uri: &str, text: &Arc<str>) -> Option<Arc<Painted>> {
        let mut files = self.files();
        let shown = files.get_mut(uri)?;
        if shown.painted.source != *text {
            shown.painted = Arc::new(carry(&shown.painted, text));
        }
        Some(Arc::clone(&shown.painted))
    }

    pub fn adopt(&self, uri: &str, painted: Painted) -> Arc<Painted> {
        let painted = Arc::new(painted);
        let mut files = self.files();
        let sent = files.remove(uri).and_then(|shown| shown.sent);
        files.insert(
            uri.to_owned(),
            Shown {
                painted: Arc::clone(&painted),
                sent,
            },
        );
        painted
    }

    pub fn settle(&self, uri: &str, painted: Painted) -> bool {
        let outdated = self
            .files()
            .get(uri)
            .is_some_and(|shown| shown.painted.tokens != painted.tokens);
        self.adopt(uri, painted);
        outdated
    }

    pub fn exchange(
        &self,
        uri: &str,
        previous: Option<&str>,
        id: &str,
        data: &[SemanticToken],
    ) -> Option<Vec<SemanticTokensEdit>> {
        let mut files = self.files();
        let shown = files.get_mut(uri)?;
        let edits = shown
            .sent
            .as_ref()
            .filter(|(sent, _)| previous == Some(sent.as_str()))
            .map(|(_, before)| edits_between(before, data));
        shown.sent = Some((id.to_owned(), data.to_vec()));
        edits
    }

    pub fn forget(&self, uri: &str) {
        self.files().remove(uri);
    }
}

fn edits_between(before: &[SemanticToken], after: &[SemanticToken]) -> Vec<SemanticTokensEdit> {
    let head = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let tail = before[head..]
        .iter()
        .rev()
        .zip(after[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let removed = before.len() - head - tail;
    let inserted = &after[head..after.len() - tail];
    if removed == 0 && inserted.is_empty() {
        return Vec::new();
    }
    vec![SemanticTokensEdit {
        start: (head * 5) as u32,
        delete_count: (removed * 5) as u32,
        data: Some(
            inserted
                .iter()
                .flat_map(|t| {
                    [
                        t.delta_line,
                        t.delta_start,
                        t.length,
                        t.token_type,
                        t.token_modifiers_bitset,
                    ]
                })
                .collect(),
        ),
    }]
}
