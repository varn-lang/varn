use vn_checker::Checker;
use vn_core::ast::{AstArena, Program};
use vn_core::{AtomInterner, DiagnosticBag};
use vn_types::ModuleDiagnostics;

use crate::{DiagnosticReport, PipelineError};

pub(crate) fn check_program(
    program: &Program,
    arena: &AstArena,
    interner: AtomInterner,
    source: &str,
    resolver: &crate::ModuleResolver,
) -> Result<vn_sem::output::CheckResult, PipelineError> {
    let result = Checker::check_with(
        program,
        arena,
        interner,
        resolver,
        vn_sem::output::CheckOptions::compile(),
    );
    if result.diagnostics.has_errors() {
        let mut reports = vec![DiagnosticReport::new(
            &program.filename,
            source,
            result.diagnostics.clone(),
        )];
        reports.extend(dependency_syntax_reports(&result.bind.deps, resolver));
        return Err(PipelineError::diagnostics_across(
            &program.filename,
            reports,
        ));
    }
    Ok(result)
}

fn dependency_syntax_reports(
    direct: &[std::sync::Arc<str>],
    resolver: &crate::ModuleResolver,
) -> Vec<DiagnosticReport> {
    use vn_sem::resolver::ImportResolver;
    let mut pending: Vec<String> = direct.iter().map(|d| d.to_string()).collect();
    let mut visited = std::collections::BTreeSet::new();
    let mut reports = Vec::new();
    while let Some(path) = pending.pop() {
        if !visited.insert(path.clone()) {
            continue;
        }
        if let Some(failure) = resolver.module_syntax_failure(&path) {
            let mut bag = DiagnosticBag::new();
            for diagnostic in &failure.diagnostics {
                bag.push(diagnostic.clone());
            }
            reports.push(DiagnosticReport::new(&path, &failure.source, bag));
        } else if let Some(bind) = resolver.module_bind(&path) {
            pending.extend(bind.deps.iter().map(|d| d.to_string()));
        }
    }
    reports.sort_by(|a, b| a.file.cmp(&b.file));
    reports
}

pub(crate) fn check_tolerant(
    program: &Program,
    arena: &AstArena,
    interner: AtomInterner,
    resolver: &crate::ModuleResolver,
) -> vn_sem::output::CheckResult {
    Checker::check_with(
        program,
        arena,
        interner,
        resolver,
        vn_sem::output::CheckOptions::tooling(),
    )
}

pub(crate) fn reject_errors(
    diagnostics: &DiagnosticBag,
    filename: &str,
    source: &str,
) -> Result<(), PipelineError> {
    if diagnostics.has_errors() {
        return Err(PipelineError::diagnostics(
            filename,
            source,
            diagnostics.clone(),
        ));
    }
    Ok(())
}

pub(crate) fn warnings_of(
    diagnostics: &DiagnosticBag,
    filename: &str,
    source: &str,
) -> Result<Option<ModuleDiagnostics>, PipelineError> {
    reject_errors(diagnostics, filename, source)?;
    Ok(module_diagnostics(diagnostics, filename))
}

pub(crate) fn module_diagnostics(
    diagnostics: &DiagnosticBag,
    filename: &str,
) -> Option<ModuleDiagnostics> {
    (!diagnostics.is_empty()).then(|| ModuleDiagnostics {
        path: filename.to_owned(),
        diagnostics: diagnostics.iter().cloned().collect(),
    })
}

pub(crate) fn reports_of(
    warnings: &[ModuleDiagnostics],
) -> Result<Vec<DiagnosticReport>, PipelineError> {
    warnings
        .iter()
        .map(|module| {
            let source = vn_modules::loader::read_module_text(&module.path).map_err(|e| {
                PipelineError::internal(format!("cannot read '{}': {e}", module.path))
            })?;
            let mut bag = DiagnosticBag::new();
            for diagnostic in &module.diagnostics {
                bag.push(diagnostic.clone());
            }
            Ok(DiagnosticReport::new(&module.path, &source, bag))
        })
        .collect()
}
