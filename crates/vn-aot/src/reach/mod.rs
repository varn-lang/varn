mod demand;
mod scan_body;
mod scan_fn;

use rustc_hash::{FxHashMap, FxHashSet};
use scan_body::scan_body;
use std::collections::{BTreeMap, VecDeque};
use vn_core::ModuleId;
use vn_types::FunctionProto;

/// Identity of a function prototype by address. Every id points into the
/// `modules` map borrowed by `analyze`, which is never mutated while the
/// solver runs, so every id stays valid (and unmoved, as `BTreeMap` nodes are
/// stable) for the whole analysis. Addresses are only compared, except in
/// `deref_proto`.
pub(super) type ProtoId = *const FunctionProto;

/// The single dereference point for `ProtoId`. See the alias contract.
pub(super) unsafe fn deref_proto<'a>(id: ProtoId) -> &'a FunctionProto {
    unsafe { &*id }
}

#[derive(Clone)]
pub(super) enum Tag {
    Function(ProtoId),
    Class(usize),
    Global(u32),
    Module(String),
    Import(String, u32),
}

#[derive(Clone)]
pub(super) enum Definition {
    Function(ProtoId),
    Class(usize),
    Alias(u32),
    Module(String),
    Import(String, u32),
}

#[derive(Default)]
pub(super) struct ModuleFacts {
    pub(super) opaque: bool,
    pub(super) definitions: FxHashMap<u32, Vec<Definition>>,
    pub(super) exports: FxHashMap<u32, Definition>,
    pub(super) classes: Vec<Vec<ProtoId>>,
}

pub(super) enum Demand {
    Global(String, u32),
    Slot(String, u32),
    Everything(String),
    Function(String, ProtoId),
}

pub(crate) struct Reachability {
    needed: FxHashSet<ProtoId>,
}

impl Reachability {
    pub(crate) fn needs(&self, proto: &FunctionProto) -> bool {
        self.needed.contains(&(proto as ProtoId))
    }
}

pub(crate) fn analyze(modules: &BTreeMap<String, FunctionProto>) -> Reachability {
    let mut solver = Solver {
        modules,
        facts: FxHashMap::default(),
        needed: FxHashSet::default(),
        seen_globals: FxHashSet::default(),
        seen_slots: FxHashSet::default(),
        seen_everything: FxHashSet::default(),
        queue: VecDeque::new(),
        canonical: FxHashMap::default(),
        unresolved: false,
    };
    for key in modules.keys() {
        solver
            .canonical
            .insert(ModuleId::from_canonical_str(key).as_str(), key.clone());
    }
    let mut escapes = Vec::new();
    for (key, body) in modules {
        let facts = scan_body(key, body, &solver, &mut escapes);
        solver.facts.insert(key.clone(), facts);
    }
    for (key, tag) in escapes {
        solver.escape(&key, &tag);
    }
    solver.run();
    Reachability {
        needed: if solver.unresolved {
            solver.everything_needed()
        } else {
            solver.needed
        },
    }
}

pub(super) struct Solver<'a> {
    pub(super) modules: &'a BTreeMap<String, FunctionProto>,
    pub(super) facts: FxHashMap<String, ModuleFacts>,
    pub(super) needed: FxHashSet<ProtoId>,
    pub(super) seen_globals: FxHashSet<(String, u32)>,
    pub(super) seen_slots: FxHashSet<(String, u32)>,
    pub(super) seen_everything: FxHashSet<String>,
    pub(super) queue: VecDeque<Demand>,
    pub(super) canonical: FxHashMap<String, String>,
    pub(super) unresolved: bool,
}

pub(super) fn canonical(spec: &str, source_file: &str) -> String {
    vn_vm::exec::modules::resolve_specifier_from_path(spec, source_file)
        .map(|id| id.as_str())
        .unwrap_or_else(|_| spec.to_owned())
}
