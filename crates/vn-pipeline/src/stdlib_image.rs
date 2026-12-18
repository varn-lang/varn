use std::collections::BTreeMap;

use vn_modules::artifact::Toolchain;
use vn_modules::library::{Distribution, Library, NativeCatalog};
use vn_modules::std_image::{ImageModule, StdImage};
use vn_modules::std_root::{SourceModule, StdProvenance};
use vn_sem::resolver::ImportResolver;
use vn_types::FunctionProto;
mod units;
use units::*;

pub fn compile_source(
    source: &str,
    path: &str,
    session: &crate::ModuleResolver,
) -> Result<FunctionProto, String> {
    compile_source_inner(source, path, false, session).map(|(proto, _)| proto)
}

pub fn compile_source_checked(
    source: &str,
    path: &str,
    session: &crate::ModuleResolver,
) -> Result<FunctionProto, String> {
    compile_source_inner(source, path, true, session).map(|(proto, _)| proto)
}

fn compile_source_inner(
    source: &str,
    path: &str,
    reject_type_errors: bool,
    session: &crate::ModuleResolver,
) -> Result<(FunctionProto, vn_tir::package::ModuleTemplates), String> {
    let (program, arena, interner) =
        crate::stages::quiet_parse::parse_module(source, path).map_err(|f| f.to_string())?;
    let check = vn_checker::Checker::check(&program, &arena, interner, session);
    lower_checked(
        source,
        path,
        &program,
        &arena,
        &check,
        reject_type_errors,
        session,
    )
}

fn lower_checked(
    source: &str,
    path: &str,
    program: &vn_core::ast::Program,
    arena: &vn_core::ast::AstArena,
    check: &vn_sem::output::CheckResult,
    reject_type_errors: bool,
    session: &crate::ModuleResolver,
) -> Result<(FunctionProto, vn_tir::package::ModuleTemplates), String> {
    if reject_type_errors && check.diagnostics.has_errors() {
        let mut msg = String::new();
        for d in check.diagnostics.errors() {
            msg.push_str(&format!(
                "\n  {path}:{}:{}: {}",
                d.range.start.line, d.range.start.column, d.message
            ));
            for related in &d.related {
                msg.push_str(&format!(
                    "
    {}: {}:{}:{}",
                    related.message,
                    related.file,
                    related.range.start.line,
                    related.range.start.column
                ));
            }
        }
        return Err(format!("type errors in stdlib module:{msg}"));
    }
    crate::stages::lower::lower_module(crate::stages::lower::LowerInput {
        program,
        arena,
        check,
        resolver: session,
        source,
        library: &crate::stages::lower::TemplateLibrary::default(),
        measure: false,
        mode: vn_compiler::CompileMode::Optimized,
    })
    .map(|lowered| (lowered.proto, lowered.templates))
    .map_err(|e| e.to_string())
}

pub fn seal(
    toolchain: Toolchain,
    natives: NativeCatalog,
    std_dir: &std::path::Path,
    sources: Vec<SourceModule>,
    previous: Option<&StdImage>,
) -> Result<Vec<u8>, String> {
    let library = Library::from_sources(
        natives,
        std_dir.to_path_buf(),
        &sources,
        StdProvenance::Flag,
    );
    let resolver = crate::ModuleResolver::hermetic(Distribution {
        toolchain,
        library: std::sync::Arc::new(library),
    });
    compile_stdlib_image(sources, &resolver, previous)
}

fn imports_of(id: &str, source: &str) -> Result<Vec<String>, String> {
    let (program, arena, interner) =
        crate::stages::quiet_parse::parse_module(source, id).map_err(|f| f.to_string())?;
    if let Some(effect) = vn_binder::effects::first_top_level_effect(&program, &arena, &interner) {
        return Err(format!(
            "{id}: a std module must only declare, but it has {effect} at its top level"
        ));
    }
    crate::stages::imports::collect_imports(&program, &arena, &interner)
        .into_iter()
        .map(|site| {
            vn_modules::layer::check_import(vn_modules::layer::Layer::Std, &site.specifier)
                .map_err(|message| format!("{id}: {message}"))?;
            Ok(site.specifier)
        })
        .collect()
}

struct ImageUnit {
    id: String,
    path: String,
    source: String,
    pure: bool,
    imports: Vec<String>,
}

fn only_declares(id: &str, source: &str) -> Result<(), String> {
    let (program, arena, interner) =
        crate::stages::quiet_parse::parse_module(source, id).map_err(|f| f.to_string())?;
    match vn_binder::effects::first_top_level_effect(&program, &arena, &interner) {
        Some(effect) => Err(format!(
            "{id}: a core or runtime module must only declare, but it has {effect} at its top level"
        )),
        None => Ok(()),
    }
}

fn recorded_imports(previous: Option<&StdImage>, id: &str, source: &str) -> Option<Vec<String>> {
    let module = previous?.module(id)?;
    (module.source == source).then(|| module.imports.lines().map(str::to_owned).collect())
}

struct Compiled {
    interface: Vec<u8>,
    bytecode: Vec<u8>,
    templates: Vec<u8>,
}

impl Compiled {
    fn carried_from(module: &ImageModule<'_>) -> Self {
        Self {
            interface: module.interface.to_vec(),
            bytecode: module.bytecode.to_vec(),
            templates: module.templates.to_vec(),
        }
    }
}

struct Analyzed<'u> {
    unit: &'u ImageUnit,
    interface: Vec<u8>,
    analysis: Option<std::sync::Arc<crate::resolver::CheckedModule>>,
}

fn analyze_unit<'u>(
    unit: &'u ImageUnit,
    session: &crate::ModuleResolver,
) -> Result<Analyzed<'u>, String> {
    let id = unit.id.as_str();
    let interface = if vn_sem::codec::has_portable_interface(id) {
        let exports = session.stdlib_exports(id);
        let Some(bind) = session.stdlib_bind(id) else {
            return Err(match compile_source_checked(&unit.source, id, session) {
                Ok(_) => format!("cannot bind {id}"),
                Err(e) => format!("cannot bind {id}: {e}"),
            });
        };
        vn_sem::codec::serialize_module_interface(&exports, &bind)
            .map_err(|e| format!("interface serialization failed for {id}: {e}"))?
    } else {
        Vec::new()
    };
    Ok(Analyzed {
        unit,
        interface,
        analysis: session.take_analysis(id),
    })
}

fn lower_unit(analyzed: &Analyzed, session: &crate::ModuleResolver) -> Result<Compiled, String> {
    let unit = analyzed.unit;
    let id = unit.id.as_str();
    if vn_core::ModuleKind::Runtime.owns(id) {
        return Ok(Compiled {
            interface: analyzed.interface.clone(),
            bytecode: Vec::new(),
            templates: Vec::new(),
        });
    }
    let (proto, templates) = match &analyzed.analysis {
        Some(analysis) => lower_checked(
            &unit.source,
            id,
            &analysis.program,
            &analysis.arena,
            &analysis.check,
            true,
            session,
        )?,
        None => compile_source_inner(&unit.source, id, true, session)?,
    };
    Ok(Compiled {
        interface: analyzed.interface.clone(),
        bytecode: postcard::to_allocvec(&proto)
            .map_err(|e| format!("bytecode serialization failed for {id}: {e}"))?,
        templates: postcard::to_allocvec(&templates)
            .map_err(|e| format!("template serialization failed for {id}: {e}"))?,
    })
}

fn on_every_core<T: Sync, R: Send>(
    items: &[T],
    work: impl Fn(&T) -> R + Sync,
) -> Result<Vec<R>, String> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .min(items.len());
    let take_until_empty = || {
        let mut done = Vec::new();
        loop {
            let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(item) = items.get(at) else {
                return done;
            };
            done.push((at, work(item)));
        }
    };
    let mut done = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                std::thread::Builder::new()
                    .stack_size(vn_core::DEEP_STACK_BYTES)
                    .spawn_scoped(scope, take_until_empty)
                    .map_err(|e| format!("cannot start a compiler thread: {e}"))
            })
            .collect::<Result<_, _>>()?;
        let mut done = Vec::with_capacity(items.len());
        for handle in handles {
            match handle.join() {
                Ok(part) => done.extend(part),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        Ok::<_, String>(done)
    })?;
    done.sort_by_key(|(at, _)| *at);
    Ok(done.into_iter().map(|(_, result)| result).collect())
}
