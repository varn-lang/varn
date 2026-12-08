use crate::module_precompile::resolve_import_specifier;
use crate::stages::imports::collect_imports;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use std::path::Path;
use vn_core::ast::{AstArena, Program};
use vn_core::diagnostics::{Diagnostic, DiagnosticBag, ErrorCode, Suggestion};
use vn_core::{AtomInterner, SourceRange};
use vn_sem::resolver::ImportResolver;

const CHAIN_ARROW: &str = " → ";

pub(crate) fn importers_first(graph: &FxHashMap<String, Vec<String>>) -> Vec<String> {
    let mut in_degree: FxHashMap<&str, usize> = FxHashMap::default();
    for (node, deps) in graph {
        in_degree.entry(node.as_str()).or_insert(0);
        for dep in deps {
            if graph.contains_key(dep.as_str()) {
                *in_degree.entry(dep.as_str()).or_insert(0) += 1;
            }
        }
    }

    let mut ready: VecDeque<&str> = {
        let mut zeros: Vec<&str> = in_degree
            .iter()
            .filter(|(_, degree)| **degree == 0)
            .map(|(&node, _)| node)
            .collect();
        zeros.sort();
        zeros.into_iter().collect()
    };

    let mut sorted: Vec<String> = Vec::with_capacity(graph.len());
    while let Some(node) = ready.pop_front() {
        sorted.push(node.to_owned());
        if let Some(deps) = graph.get(node) {
            let mut newly_ready: Vec<&str> = Vec::new();
            for dep in deps {
                if let Some(degree) = in_degree.get_mut(dep.as_str()) {
                    *degree = degree.saturating_sub(1);
                    if *degree == 0 {
                        newly_ready.push(dep.as_str());
                    }
                }
            }
            newly_ready.sort();
            ready.extend(newly_ready);
        }
    }
    sorted
}

pub(crate) fn find<'a>(
    graph: &'a FxHashMap<String, Vec<String>>,
    entry: &'a str,
) -> Option<Vec<&'a str>> {
    let mut path = vec![(entry, 0usize)];
    let mut open: FxHashSet<&str> = std::iter::once(entry).collect();
    let mut done: FxHashSet<&str> = FxHashSet::default();
    while let Some((node, next)) = path.last_mut() {
        let node: &str = node;
        let Some(dep) = graph.get(node).and_then(|deps| deps.get(*next)) else {
            open.remove(node);
            done.insert(node);
            path.pop();
            continue;
        };
        *next += 1;
        let dep = dep.as_str();
        if open.contains(dep) {
            let mut cycle: Vec<&str> = path
                .iter()
                .map(|(module, _)| *module)
                .skip_while(|module| *module != dep)
                .collect();
            cycle.push(dep);
            return Some(cycle);
        }
        if !done.contains(dep) {
            open.insert(dep);
            path.push((dep, 0));
        }
    }
    None
}

pub(crate) struct ClosingModule<'a> {
    pub path: &'a str,
    pub source: &'a str,
    pub program: &'a Program,
    pub arena: &'a AstArena,
    pub interner: &'a AtomInterner,
}

fn diagnostic(cycle: &[&str], file: &str, range: Option<SourceRange>) -> Diagnostic {
    let chain = cycle
        .iter()
        .map(|module| vn_core::paths::relative_to_cwd(module))
        .collect::<Vec<_>>()
        .join(CHAIN_ARROW);
    let found = Diagnostic::error(ErrorCode::ImportCycle, format!("import cycle: {chain}"))
        .with_file(file)
        .with_suggestion(Suggestion::new(
            "move what these modules share into one that imports none of them",
        ));
    match range {
        Some(range) => found.with_range(range),
        None => found,
    }
}

pub(crate) fn report(
    cycle: &[&str],
    closing: ClosingModule<'_>,
    leads_back: impl Fn(&str) -> bool,
) -> crate::PipelineError {
    let range = collect_imports(closing.program, closing.arena, closing.interner)
        .into_iter()
        .find(|site| leads_back(&site.specifier))
        .map(|site| site.range);
    let mut diagnostics = DiagnosticBag::new();
    diagnostics.push(diagnostic(cycle, closing.path, range));
    crate::PipelineError::diagnostics(closing.path, closing.source, diagnostics)
}

pub(crate) fn through(
    resolver: &dyn ImportResolver,
    path: &str,
    program: &Program,
    arena: &AstArena,
    interner: &AtomInterner,
) -> Option<Diagnostic> {
    let this = vn_modules::canonical_or_original(Path::new(path));
    let dir = Path::new(&this).parent()?;
    collect_imports(program, arena, interner)
        .into_iter()
        .find_map(|site| {
            let target =
                resolve_import_specifier(resolver.library(), &site.specifier, dir).ok()??;
            let back = chain_to(resolver, target, &this)?;
            let cycle: Vec<&str> = std::iter::once(this.as_str())
                .chain(back.iter().map(String::as_str))
                .collect();
            Some(diagnostic(&cycle, path, Some(site.range)))
        })
}

fn chain_to(resolver: &dyn ImportResolver, from: String, goal: &str) -> Option<Vec<String>> {
    let mut seen: FxHashSet<String> = std::iter::once(from.clone()).collect();
    let mut pending = vec![vec![from]];
    while let Some(chain) = pending.pop() {
        let module = chain.last()?;
        if module == goal {
            return Some(chain);
        }
        if vn_core::ModuleKind::of(module).is_some() {
            continue;
        }
        let Some(bind) = resolver.module_bind(module) else {
            continue;
        };
        for dep in bind.deps.iter().map(ToString::to_string) {
            if seen.insert(dep.clone()) {
                let mut longer = chain.clone();
                longer.push(dep);
                pending.push(longer);
            }
        }
    }
    None
}
