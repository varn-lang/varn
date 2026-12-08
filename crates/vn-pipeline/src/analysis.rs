use vn_core::DiagnosticBag;
use vn_sem::output::{CheckOptions, Interrupt};

use crate::stages::lex::Tokens;
use crate::stages::parse::Parsed;
use crate::{Session, Source};

pub struct Analysis {
    pub tokens: Tokens,
    pub parsed: Parsed,
    pub checked: vn_sem::output::CheckResult,
    pub syntax: DiagnosticBag,
}

impl Session {
    pub fn analyze(&self, source: &Source) -> Analysis {
        self.analyze_with(source, CheckOptions::tooling())
    }

    pub fn analyze_until(&self, source: &Source, interrupt: Interrupt) -> Analysis {
        self.analyze_with(
            source,
            CheckOptions {
                interrupt,
                ..CheckOptions::tooling()
            },
        )
    }

    pub fn outline(&self, source: &Source) -> Analysis {
        self.analyze_with(source, CheckOptions::outline())
    }

    fn analyze_with(&self, source: &Source, options: CheckOptions) -> Analysis {
        let (tokens, mut syntax) = crate::stages::lex::scan_tolerant(source.text(), source.path());
        let (parsed, syntactic) = crate::stages::parse::parse_tolerant(
            tokens.tokens.clone(),
            tokens.lexeme_buf.clone(),
            &tokens.trivia,
            source.path(),
        );
        syntax.extend(syntactic);
        let mut checked = crate::stages::check::check_tolerant(
            &parsed.program,
            &parsed.arena,
            parsed.interner.clone(),
            self.resolver(),
            options,
        );
        let cycle = crate::import_graph::through(
            self.resolver(),
            source.path(),
            &parsed.program,
            &parsed.arena,
            &parsed.interner,
        );
        if let Some(cycle) = cycle {
            checked.diagnostics.push(cycle);
        }
        Analysis {
            tokens,
            parsed,
            checked,
            syntax,
        }
    }
}
