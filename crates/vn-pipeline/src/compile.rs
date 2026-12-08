use crate::executable::precompiled_modules;
use crate::stages::lower::{lower_module, LowerInput, Lowered};
use crate::{Executable, PipelineError};
use std::time::{Duration, Instant};
use vn_core::ast::{AstArena, Program};
use vn_sem::resolver::ImportResolver;
use vn_types::{CompiledProgram, TestEntry};

pub(crate) struct Built {
    pub executable: Executable,
    pub lower: Duration,
    pub optimize: Duration,
    pub link: Duration,
    pub(crate) source_hashes: std::collections::BTreeMap<String, u64>,
    pub(crate) resolutions: Vec<vn_types::ImportResolution>,
    pub(crate) warnings: Vec<vn_types::ModuleDiagnostics>,
}

fn test_entries(
    check: &vn_sem::output::CheckResult,
    tir: &vn_tir::TirModule,
) -> Result<Vec<TestEntry>, PipelineError> {
    check
        .test_targets
        .iter()
        .map(|target| {
            let global = tir
                .global_names
                .iter()
                .position(|name| name == &target.name)
                .ok_or_else(|| {
                    PipelineError::internal(format!(
                        "test function '{}' has no module global",
                        target.name
                    ))
                })?;
            Ok(TestEntry {
                name: target.name.to_string(),
                is_async: target.is_async,
                global: global as u32,
            })
        })
        .collect()
}

pub(crate) fn build_executable(
    program: &Program,
    arena: &AstArena,
    source: &str,
    check: &vn_sem::output::CheckResult,
    resolver: &crate::ModuleResolver,
    measure: bool,
    mode: vn_compiler::CompileMode,
) -> Result<Built, PipelineError> {
    let lowering = Instant::now();
    let found = crate::module_precompile::discover(
        resolver,
        program,
        arena,
        source,
        &program.filename,
        &check.bind.interner,
    )?;
    let dependencies = crate::module_precompile::lower_dependencies(&found, resolver, mode)?;
    let Lowered {
        tir,
        proto,
        optimize,
        ..
    } = lower_module(LowerInput {
        program,
        arena,
        check,
        resolver,
        source,
        library: &dependencies.library,
        measure,
        mode,
    })?;
    let lower = lowering.elapsed().saturating_sub(optimize);

    let linking = Instant::now();
    let graph_build = crate::module_precompile::assemble_graph(found, dependencies, &proto);

    let mut class_tables = graph_build.class_tables.clone();
    class_tables.insert(
        program.filename.to_string(),
        crate::link::class::ModuleClasses {
            classes: tir.classes.clone(),
            origins: tir
                .class_origins
                .iter()
                .map(|o| o.as_ref().map(|s| s.to_string()))
                .collect(),
            types: tir.types.clone(),
        },
    );
    crate::link::class::verify_foreign_layouts(&class_tables).map_err(PipelineError::internal)?;

    let tests = test_entries(check, &tir)?;
    let required_native_modules = crate::native_requirements::required_native_modules(
        &graph_build.modules,
        resolver.library(),
    );
    let mut required_capabilities = graph_build.required_capabilities;
    required_capabilities.extend(check.required_capabilities.iter().cloned());
    let required_capabilities = required_capabilities.into_iter().collect();
    let mut warnings: Vec<_> =
        crate::stages::check::module_diagnostics(&check.diagnostics, &program.filename)
            .into_iter()
            .collect();
    warnings.extend(graph_build.warnings);
    let compiled = CompiledProgram {
        entry_path: graph_build.entry_path,
        modules: graph_build.modules,
        tests,
        required_native_modules,
        required_capabilities,
    };

    Ok(Built {
        executable: Executable {
            entry_proto: proto,
            precompiled: precompiled_modules(&compiled),
            tests: compiled.tests.clone(),
            program: compiled,
            deps: graph_build.deps,
        },
        source_hashes: graph_build.source_hashes,
        resolutions: graph_build.resolutions,
        warnings,
        lower,
        optimize,
        link: linking.elapsed(),
    })
}
