use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::collections::BTreeMap;
use std::collections::VecDeque;
use std::path::Path;
use vn_core::fingerprint::fingerprint;
use vn_sem::resolver::ImportResolver;

use vn_compiler::FunctionProto;
use vn_core::ast::{AstArena, Program};
use vn_types::ImportResolution;

type Resolutions = BTreeMap<(String, String), Option<String>>;

pub struct ModuleGraphBuild {
    pub entry_path: String,
    pub modules: BTreeMap<String, FunctionProto>,
    pub source_hashes: BTreeMap<String, u64>,
    pub resolutions: Vec<ImportResolution>,

    pub deps: HashMap<String, Vec<String>>,
    pub class_tables: HashMap<String, crate::link::class::ModuleClasses>,
    pub warnings: Vec<vn_types::ModuleDiagnostics>,
}

type NodeSources = HashMap<String, (String, Program, AstArena, vn_core::AtomInterner)>;

pub(crate) struct Discovered {
    canonical_entry: String,
    graph: HashMap<String, Vec<String>>,
    source_hashes: BTreeMap<String, u64>,
    node_sources: NodeSources,
    resolutions: Resolutions,
    sorted: Vec<String>,
}

fn modules_of<'a>(
    entry: crate::authority::Module<'a>,
    node_sources: &'a NodeSources,
) -> Vec<crate::authority::Module<'a>> {
    let mut modules: Vec<crate::authority::Module<'a>> = node_sources
        .iter()
        .map(
            |(path, (source, program, arena, interner))| crate::authority::Module {
                path,
                source,
                program,
                arena,
                interner,
            },
        )
        .collect();
    modules.push(entry);
    modules.sort_by(|a, b| a.path.cmp(b.path));
    modules
}

pub(crate) fn required_capabilities(
    session: &crate::ModuleResolver,
    source: &str,
    path: &str,
) -> Result<Vec<String>, crate::PipelineError> {
    let (program, arena, interner) = crate::stages::quiet_parse::parse_module(source, path)?;
    let found = discover(session, &program, &arena, source, path, &interner)?;
    let entry = crate::authority::Module {
        path: &found.canonical_entry,
        source,
        program: &program,
        arena: &arena,
        interner: &interner,
    };
    crate::authority::required(session, &modules_of(entry, &found.node_sources))
}

pub(crate) fn discover(
    session: &crate::ModuleResolver,
    entry_program: &Program,
    entry_arena: &AstArena,
    entry_source: &str,
    entry_path: &str,
    entry_interner: &vn_core::AtomInterner,
) -> Result<Discovered, crate::PipelineError> {
    let canonical_entry = vn_modules::canonical_or_original(Path::new(entry_path));

    let mut graph: HashMap<String, Vec<String>> = HashMap::default();
    let mut source_hashes: BTreeMap<String, u64> = BTreeMap::new();
    source_hashes.insert(
        canonical_entry.clone(),
        fingerprint(entry_source.as_bytes()),
    );

    let mut node_sources: NodeSources = HashMap::default();
    let mut resolutions = Resolutions::new();

    let entry_dir = Path::new(&canonical_entry)
        .parent()
        .unwrap_or_else(|| Path::new("."));

    let mut entry_deps = Vec::new();
    for site in crate::stages::imports::collect_imports(entry_program, entry_arena, entry_interner)
    {
        let spec = site.specifier;
        if let Some(dep_path) = record_resolution(session, &spec, entry_dir, &mut resolutions)
            .map_err(|e| format!("{e}\n  imported from: {entry_path}"))?
        {
            entry_deps.push(dep_path);
        }
    }
    graph.insert(canonical_entry.clone(), entry_deps.clone());

    let mut queue: VecDeque<String> = entry_deps.into_iter().collect();
    let mut enqueued: HashSet<String> = HashSet::default();
    enqueued.insert(canonical_entry.clone());

    while let Some(module_path) = queue.pop_front() {
        if enqueued.contains(&module_path) {
            continue;
        }
        enqueued.insert(module_path.clone());

        if session.library().module(&module_path).is_some() {
            graph.insert(module_path.clone(), Vec::new());
            continue;
        }

        let source = read_module_source(session, &module_path)
            .map_err(|e| format!("cannot read module '{module_path}': {e}"))?;
        source_hashes.insert(module_path.clone(), fingerprint(source.as_bytes()));

        let (program, arena, interner) =
            crate::stages::quiet_parse::parse_module(&source, &module_path)?;

        let module_dir = Path::new(&module_path)
            .parent()
            .unwrap_or_else(|| Path::new("."));

        let mut deps = Vec::new();
        for site in crate::stages::imports::collect_imports(&program, &arena, &interner) {
            let child_spec = site.specifier;
            if let Some(child_path) =
                record_resolution(session, &child_spec, module_dir, &mut resolutions)
                    .map_err(|e| format!("{e}\n  imported from: {module_path}"))?
            {
                deps.push(child_path.clone());
                if !enqueued.contains(&child_path) {
                    queue.push_back(child_path);
                }
            }
        }

        graph.insert(module_path.clone(), deps);
        node_sources.insert(module_path, (source, program, arena, interner));
    }

    if let Some(cycle) = crate::import_graph::find(&graph, &canonical_entry) {
        let (closer, target) = (cycle[cycle.len() - 2], cycle[cycle.len() - 1]);
        let (source, program, arena, interner) = match node_sources.get(closer) {
            Some((source, program, arena, interner)) => (source.as_str(), program, arena, interner),
            None => (entry_source, entry_program, entry_arena, entry_interner),
        };
        let closer_dir = Path::new(closer)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_string_lossy()
            .into_owned();
        return Err(crate::import_graph::report(
            &cycle,
            crate::import_graph::ClosingModule {
                path: closer,
                source,
                program,
                arena,
                interner,
            },
            |specifier| {
                resolutions
                    .get(&(closer_dir.clone(), specifier.to_owned()))
                    .and_then(Option::as_deref)
                    == Some(target)
            },
        ));
    }

    let sorted = crate::import_graph::importers_first(&graph);

    let entry = crate::authority::Module {
        path: &canonical_entry,
        source: entry_source,
        program: entry_program,
        arena: entry_arena,
        interner: entry_interner,
    };
    source_hashes.extend(crate::authority::enforce(
        session,
        &modules_of(entry, &node_sources),
    )?);

    Ok(Discovered {
        canonical_entry,
        graph,
        source_hashes,
        node_sources,
        resolutions,
        sorted,
    })
}

pub fn check_module_graph(
    entry_program: &Program,
    entry_arena: &AstArena,
    entry_source: &str,
    entry_path: &str,
    entry_interner: &vn_core::AtomInterner,
    session: &crate::ModuleResolver,
) -> Result<Vec<vn_types::ModuleDiagnostics>, crate::PipelineError> {
    let found = discover(
        session,
        entry_program,
        entry_arena,
        entry_source,
        entry_path,
        entry_interner,
    )?;
    let mut warnings: Vec<vn_types::ModuleDiagnostics> = Vec::new();
    for module_path in found.sorted.iter().rev() {
        if *module_path == found.canonical_entry {
            continue;
        }
        let Some((module_source, program, arena, interner)) = found.node_sources.get(module_path)
        else {
            continue;
        };
        let check = check_node(program, arena, interner, session);
        if let Some(report) =
            crate::stages::check::warnings_of(&check.diagnostics, &program.filename, module_source)?
        {
            warnings.push(report);
        }
        crate::stages::lower::check_exports(program, session)?;
    }
    Ok(warnings)
}

fn check_node(
    program: &Program,
    arena: &AstArena,
    interner: &vn_core::AtomInterner,
    session: &crate::ModuleResolver,
) -> vn_sem::output::CheckResult {
    vn_checker::Checker::check_with(
        program,
        arena,
        interner.clone(),
        session,
        vn_sem::output::CheckOptions::compile(),
    )
}

pub(crate) struct Dependencies {
    modules: BTreeMap<String, FunctionProto>,
    class_tables: HashMap<String, crate::link::class::ModuleClasses>,
    warnings: Vec<vn_types::ModuleDiagnostics>,
    pub(crate) library: crate::stages::lower::TemplateLibrary,
}

pub(crate) fn lower_dependencies(
    found: &Discovered,
    session: &crate::ModuleResolver,
    mode: vn_compiler::CompileMode,
) -> Result<Dependencies, crate::PipelineError> {
    let mut dependencies = Dependencies {
        modules: BTreeMap::new(),
        class_tables: HashMap::default(),
        warnings: Vec::new(),
        library: crate::stages::lower::TemplateLibrary::default(),
    };

    for module_path in found.sorted.iter().rev() {
        if *module_path == found.canonical_entry {
            continue;
        }
        let Some((module_source, program, arena, interner)) = found.node_sources.get(module_path)
        else {
            continue;
        };

        let check = check_node(program, arena, interner, session);

        if let Some(report) =
            crate::stages::check::warnings_of(&check.diagnostics, &program.filename, module_source)?
        {
            dependencies.warnings.push(report);
        }
        let lowered = crate::stages::lower::lower_module(crate::stages::lower::LowerInput {
            program,
            arena,
            check: &check,
            resolver: session,
            source: module_source,
            library: &dependencies.library,
            measure: false,
            mode,
        })
        .map_err(|e| {
            crate::PipelineError::internal(format!("compile error in '{module_path}': {e}"))
        })?;
        dependencies.class_tables.insert(
            module_path.clone(),
            crate::link::class::ModuleClasses {
                classes: lowered.tir.classes.clone(),
                origins: lowered
                    .tir
                    .class_origins
                    .iter()
                    .map(|o| o.as_ref().map(|s| s.to_string()))
                    .collect(),
                types: lowered.tir.types.clone(),
            },
        );
        dependencies.library.insert(module_path, lowered.templates);
        dependencies
            .modules
            .insert(module_path.clone(), lowered.proto);
    }
    Ok(dependencies)
}

pub(crate) fn assemble_graph(
    found: Discovered,
    dependencies: Dependencies,
    entry_proto: &FunctionProto,
) -> ModuleGraphBuild {
    let Dependencies {
        mut modules,
        class_tables,
        warnings,
        ..
    } = dependencies;
    modules.insert(found.canonical_entry.clone(), entry_proto.clone());
    ModuleGraphBuild {
        entry_path: found.canonical_entry,
        modules,
        source_hashes: found.source_hashes,
        resolutions: found
            .resolutions
            .into_iter()
            .map(|((from_dir, specifier), target)| ImportResolution {
                from_dir,
                specifier,
                target,
            })
            .collect(),
        deps: found.graph,
        class_tables,
        warnings,
    }
}

fn read_module_source(
    session: &crate::ModuleResolver,
    module_path: &str,
) -> Result<String, String> {
    session
        .read_text(module_path)
        .map(|text| text.to_string())
        .map_err(|e| e.to_string())
}

fn record_resolution(
    session: &crate::ModuleResolver,
    specifier: &str,
    module_dir: &Path,
    resolutions: &mut Resolutions,
) -> Result<Option<String>, String> {
    let target = resolve_import_specifier(session.library(), specifier, module_dir)?;
    resolutions.insert(
        (
            module_dir.to_string_lossy().into_owned(),
            specifier.to_owned(),
        ),
        target.clone(),
    );
    Ok(target)
}

pub(crate) fn resolve_import_specifier(
    library: &vn_modules::library::Library,
    specifier: &str,
    module_dir: &Path,
) -> Result<Option<String>, String> {
    use vn_core::ImportSpecifier;

    match ImportSpecifier::parse(specifier) {
        ImportSpecifier::Stdlib(_) | ImportSpecifier::Core(_) => {
            let known = library.module(specifier).is_some();
            Ok(known.then(|| specifier.to_owned()))
        }

        ImportSpecifier::Runtime(_) => Ok(Some(specifier.to_owned())),
        ImportSpecifier::Relative(_) => {
            match vn_modules::resolver::resolve_in(specifier, module_dir)? {
                vn_core::ModuleId::Local(p) if Path::new(p.as_ref()).exists() => {
                    Ok(Some(p.to_string()))
                }
                vn_core::ModuleId::Local(_)
                | vn_core::ModuleId::Core(_)
                | vn_core::ModuleId::Std(_)
                | vn_core::ModuleId::Runtime(_)
                | vn_core::ModuleId::Package { .. } => Ok(None),
            }
        }
        ImportSpecifier::Package(_) => {
            vn_modules::resolve_pkg_specifier(module_dir, specifier).map(Some)
        }
    }
}
