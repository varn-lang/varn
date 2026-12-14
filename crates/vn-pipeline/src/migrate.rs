use vn_core::{Applicability, Diagnostic, ErrorCode};

use crate::lint::first_syntax_error;
use crate::{Session, Source};

const MAX_MIGRATE_PASSES: usize = 5;

impl Session {
    pub fn migrate(&self, path: &str, text: &str) -> Result<(String, usize), String> {
        let mut text = text.to_owned();
        let mut total = 0;
        for _ in 0..MAX_MIGRATE_PASSES {
            let analysis = self.analyze(&Source::virtual_source(path, &text));
            if let Some(message) = first_syntax_error(&analysis) {
                return Err(message);
            }
            let found: Vec<Diagnostic> = analysis
                .checked
                .diagnostics
                .all()
                .iter()
                .filter(|d| is_migration(d, path))
                .cloned()
                .collect();
            let (rewritten, applied) = vn_lint::apply_fixes(&text, &found);
            if applied == 0 {
                break;
            }
            total += applied;
            text = rewritten;
        }
        Ok((text, total))
    }
}

fn is_migration(diagnostic: &Diagnostic, path: &str) -> bool {
    diagnostic.code == ErrorCode::DeprecatedUse
        && (diagnostic.file.is_empty() || &*diagnostic.file == path)
        && diagnostic
            .suggestions
            .iter()
            .any(|s| s.applicability == Applicability::Automatic)
}
