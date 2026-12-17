use std::collections::BTreeMap;

use vn_modules::artifact::Toolchain;
use vn_modules::library::{Distribution, Library, NativeCatalog};
use vn_modules::std_image::{ImageModule, StdImage};
use vn_modules::std_root::{SourceModule, StdProvenance};
use vn_sem::resolver::ImportResolver;
use vn_types::FunctionProto;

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

fn declared_units(library: &Library, ids: Vec<&'static str>) -> Result<Vec<ImageUnit>, String> {
    ids.into_iter()
        .map(|id| {
            let spec = library
                .spec_for(id)
                .ok_or_else(|| format!("module without spec: {id}"))?;
            let source = library
                .module(id)
                .map(|m| m.source)
                .ok_or_else(|| format!("module without source: {id}"))?;
            only_declares(id, source)?;
            Ok(ImageUnit {
                id: id.to_owned(),
                path: spec.vn_source.to_owned(),
                source: source.to_owned(),
                pure: spec.pure,
                imports: Vec::new(),
            })
        })
        .collect()
}

fn recorded_imports(previous: Option<&StdImage>, id: &str, source: &str) -> Option<Vec<String>> {
    let module = previous?.module(id)?;
    (module.source == source).then(|| module.imports.lines().map(str::to_owned).collect())
}

fn std_units(
    sources: Vec<SourceModule>,
    previous: Option<&StdImage>,
) -> Result<Vec<ImageUnit>, String> {
    let mut units = Vec::new();
    let mut failures = String::new();
    for module in sources {
        let source = module.source;
        let imports = recorded_imports(previous, &module.id, &source)
            .map_or_else(|| imports_of(&module.id, &source), Ok);
        match imports {
            Ok(imports) => units.push(ImageUnit {
                pure: !imports
                    .iter()
                    .any(|spec| vn_core::ModuleKind::Runtime.owns(spec)),
                id: module.id,
                path: module.path,
                source,
                imports,
            }),
            Err(e) => failures.push_str(&format!("\n{e}")),
        }
    }
    if failures.is_empty() {
        Ok(units)
    } else {
        Err(failures)
    }
}

fn inputs_of(unit: &ImageUnit, units: &BTreeMap<&str, &ImageUnit>) -> u64 {
    let mut reached: BTreeMap<&str, &ImageUnit> = BTreeMap::new();
    reached.insert(&unit.id, unit);
    let mut pending: Vec<&str> = unit.imports.iter().map(String::as_str).collect();
    while let Some(specifier) = pending.pop() {
        if reached.contains_key(specifier)
            || vn_core::ModuleKind::Runtime.owns(specifier)
            || vn_core::ModuleKind::Core.owns(specifier)
        {
            continue;
        }
        let Some(dependency) = units.get(specifier) else {
            reached.extend(units.iter().map(|(id, unit)| (*id, *unit)));
            break;
        };
        reached.insert(&dependency.id, dependency);
        pending.extend(dependency.imports.iter().map(String::as_str));
    }
    let mut stamp = unit.id.clone().into_bytes();
    for (id, dependency) in reached {
        stamp.extend_from_slice(id.as_bytes());
        stamp.extend_from_slice(
            &vn_core::fingerprint::fingerprint(dependency.source.as_bytes()).to_le_bytes(),
        );
    }
    vn_core::fingerprint::fingerprint(&stamp)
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

fn compile_stdlib_image(
    sources: Vec<SourceModule>,
    session: &crate::ModuleResolver,
    previous: Option<&StdImage>,
) -> Result<Vec<u8>, String> {
    let mut units = declared_units(session.library(), session.library().core_module_ids())?;
    units.extend(declared_units(
        session.library(),
        session.library().runtime_module_ids(),
    )?);
    units.extend(std_units(sources, previous)?);
    let by_id: BTreeMap<&str, &ImageUnit> =
        units.iter().map(|unit| (unit.id.as_str(), unit)).collect();

    let mut compiled = Vec::with_capacity(units.len());
    let mut changed = Vec::new();
    for unit in &units {
        let inputs = inputs_of(unit, &by_id);
        match previous
            .and_then(|image| image.module(&unit.id))
            .filter(|module| module.inputs == inputs)
        {
            Some(module) => {
                if !module.interface.is_empty() {
                    session.reuse_interface(&unit.id, module.interface);
                }
                compiled.push((unit, inputs, Compiled::carried_from(&module)));
            }
            None => changed.push((unit, inputs)),
        }
    }

    let core_snapshot = vn_sem::cores::encode_core_snapshot(
        &vn_sem::resolver::ImportResolver::core_exports(session),
        &vn_sem::resolver::ImportResolver::core_members(session),
    )?;

    let mut pending = Vec::with_capacity(changed.len());
    let mut failures = String::new();
    for (unit, inputs) in changed {
        match analyze_unit(unit, session) {
            Ok(analyzed) => pending.push((inputs, analyzed)),
            Err(e) => failures.push_str(&format!("\n{e}")),
        }
    }
    let lowered = on_every_core(&pending, |(_, analyzed)| lower_unit(analyzed, session))?;
    for ((inputs, analyzed), result) in pending.iter().zip(lowered) {
        match result {
            Ok(done) => compiled.push((analyzed.unit, *inputs, done)),
            Err(e) => failures.push_str(&format!("\n{e}")),
        }
    }
    if !failures.is_empty() {
        return Err(failures);
    }

    let imports: Vec<String> = compiled
        .iter()
        .map(|(unit, _, _)| unit.imports.join("\n"))
        .collect();
    let modules = compiled
        .iter()
        .zip(&imports)
        .map(|((unit, inputs, done), imports)| ImageModule {
            id: &unit.id,
            path: &unit.path,
            pure: unit.pure,
            interface: &done.interface,
            bytecode: &done.bytecode,
            templates: &done.templates,
            source: &unit.source,
            inputs: *inputs,
            imports,
        })
        .collect();
    Ok(vn_modules::std_image::write_image(
        session.identity(),
        env!("CARGO_PKG_VERSION"),
        vn_core::HOST_API_VERSION,
        &core_snapshot,
        modules,
    ))
}
