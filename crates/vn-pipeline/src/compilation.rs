use std::time::{Duration, Instant};

use vn_core::AtomInterner;

use crate::cache::CacheLookup;
use crate::request::{CachePolicy, Goal, Request};
use crate::stages::lex::Tokens;
use crate::stages::parse::Parsed;
use crate::{Executable, ModuleResolver, PipelineError, Session, Source};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Lex,
    Parse,
    Check,
    Lower,
    Optimize,
    Link,
}

pub enum CacheStatus {
    Bypassed,
    Hit,
    Absent,
    Stale(String),
    Unreadable(String),
    WriteFailed(String),
}

pub struct Compilation {
    pub source: Source,
    pub tokens: Option<Tokens>,
    pub parsed: Option<Parsed>,
    pub checked: Option<vn_sem::output::CheckResult>,
    pub executable: Option<Executable>,
    pub failure: Option<PipelineError>,
    pub warnings: Vec<crate::DiagnosticReport>,
    pub required_capabilities: Vec<String>,
    pub timings: Vec<(Stage, Duration)>,
    pub cache: CacheStatus,
}

impl Compilation {
    fn new(source: Source) -> Compilation {
        Compilation {
            source,
            tokens: None,
            parsed: None,
            checked: None,
            executable: None,
            failure: None,
            warnings: Vec::new(),
            required_capabilities: Vec::new(),
            timings: Vec::new(),
            cache: CacheStatus::Bypassed,
        }
    }

    pub fn interner(&self) -> Option<&AtomInterner> {
        match (&self.checked, &self.parsed) {
            (Some(checked), _) => Some(&checked.bind.interner),
            (None, Some(parsed)) => Some(&parsed.interner),
            (None, None) => None,
        }
    }

    pub fn into_executable(self) -> Result<Executable, PipelineError> {
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        self.executable
            .ok_or_else(|| PipelineError::internal("the compilation stopped before the executable"))
    }

    fn timed<T>(&mut self, stage: Stage, work: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let out = work();
        self.timings.push((stage, start.elapsed()));
        out
    }

    fn advance(
        &mut self,
        resolver: &ModuleResolver,
        request: Request,
    ) -> Result<(), PipelineError> {
        let cacheable = request.goal == Goal::Executable
            && request.cache == CachePolicy::Use
            && matches!(self.source, Source::File { .. });
        let cache_key =
            cacheable.then(|| crate::cache::compile_cache_key(resolver, self.source.path()));

        if let Some(key) = cache_key {
            match crate::cache::load_cached_program(resolver, key, self.source.text()) {
                Ok(CacheLookup::Hit(entry)) => {
                    self.cache = CacheStatus::Hit;
                    self.warnings = crate::stages::check::reports_of(resolver, &entry.warnings)?;
                    self.executable = Some(Executable::from_program(entry.program)?);
                    return Ok(());
                }
                Ok(CacheLookup::Absent) => self.cache = CacheStatus::Absent,
                Ok(CacheLookup::Stale(reason)) => self.cache = CacheStatus::Stale(reason),
                Err(e) => self.cache = CacheStatus::Unreadable(e),
            }
        }

        let source = self.source.clone();
        let (tokens, lex_diagnostics) = self.timed(Stage::Lex, || {
            crate::stages::lex::scan_tolerant(source.text(), source.path())
        });
        let (token_vec, lexeme_buf, trivia) = (
            tokens.tokens.clone(),
            tokens.lexeme_buf.clone(),
            tokens.trivia.clone(),
        );
        self.tokens = Some(tokens);
        if request.goal == Goal::Tokens {
            return if lex_diagnostics.is_empty() {
                Ok(())
            } else {
                Err(PipelineError::diagnostics(
                    source.path(),
                    source.text(),
                    lex_diagnostics,
                ))
            };
        }

        let (parsed, mut diagnostics) = self.timed(Stage::Parse, || {
            crate::stages::parse::parse_tolerant(token_vec, lexeme_buf, &trivia, source.path())
        });
        diagnostics.extend(lex_diagnostics);
        if !diagnostics.is_empty() {
            return Err(PipelineError::diagnostics(
                source.path(),
                source.text(),
                diagnostics,
            ));
        }
        if request.goal == Goal::Ast {
            self.parsed = Some(parsed);
            return Ok(());
        }

        let checked = self.timed(Stage::Check, || {
            crate::stages::check::check_program(
                &parsed.program,
                &parsed.arena,
                parsed.interner.clone(),
                source.text(),
                resolver,
            )
        });
        self.parsed = Some(parsed);
        let checked = checked?;
        let entry_report = (!checked.diagnostics.is_empty()).then(|| {
            crate::DiagnosticReport::new(source.path(), source.text(), checked.diagnostics.clone())
        });
        self.warnings = entry_report.into_iter().collect();
        self.checked = Some(checked);
        if request.goal == Goal::Checked {
            let parsed = self
                .parsed
                .as_ref()
                .ok_or_else(|| PipelineError::internal("the checked stage left no parse"))?;
            let start = Instant::now();
            let (reports, mut required) = crate::module_precompile::check_module_graph(
                &parsed.program,
                &parsed.arena,
                source.text(),
                &parsed.program.filename,
                &parsed.interner,
                resolver,
            )?;
            if let Some(checked) = self.checked.as_ref() {
                required.extend(checked.required_capabilities.iter().cloned());
            }
            required.sort();
            required.dedup();
            self.required_capabilities = required;
            self.timings.push((Stage::Check, start.elapsed()));
            self.warnings
                .extend(crate::stages::check::reports_of(resolver, &reports)?);
            return Ok(());
        }

        let (parsed, checked) = match (&self.parsed, &self.checked) {
            (Some(parsed), Some(checked)) => (parsed, checked),
            (None, _) | (_, None) => {
                return Err(PipelineError::internal(
                    "the checked stage left no products",
                ));
            }
        };
        let built = crate::compile::build_executable(
            &parsed.program,
            &parsed.arena,
            source.text(),
            checked,
            resolver,
            request.measure_optimizer,
            request.mode,
        )?;
        self.timings.push((Stage::Lower, built.lower));
        if request.measure_optimizer {
            self.timings.push((Stage::Optimize, built.optimize));
        }
        self.timings.push((Stage::Link, built.link));
        let executable = built.executable;
        let entry_reports = self.warnings.len();
        let dependency_warnings = &built.warnings[entry_reports..];
        self.warnings.extend(crate::stages::check::reports_of(
            resolver,
            dependency_warnings,
        )?);

        let executable = match cache_key {
            Some(key) => {
                let entry = crate::cache::CacheEntry {
                    source_hashes: built.source_hashes,
                    resolutions: built.resolutions,
                    warnings: built.warnings,
                    program: executable.program,
                };
                if let Err(e) = crate::cache::store_cached_program(resolver.identity(), key, &entry)
                {
                    self.cache = CacheStatus::WriteFailed(e.to_string());
                }
                crate::Executable {
                    program: entry.program,
                    ..executable
                }
            }
            None => executable,
        };
        self.executable = Some(executable);
        Ok(())
    }
}

impl Session {
    pub fn compile(&self, source: Source, request: Request) -> Compilation {
        let mut compilation = Compilation::new(source);
        if let Err(failure) = compilation.advance(self.resolver(), request) {
            compilation.failure = Some(failure);
        }
        compilation
    }
}
