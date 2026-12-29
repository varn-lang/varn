use super::model::{PortableCore, PortableModule};
use crate::bind::{BindResult, TypeMembers};
use crate::scope::{CheckerScope, ScopeArena, ScopeId, ScopeKind};
use crate::symbol::{Symbol, SymbolArena, SymbolId};
use crate::types::{CheckerTyId, CheckerTyTable, ClassMemberInfo};
use std::collections::BTreeSet;
use vn_core::{Atom, AtomInterner};

#[derive(Default)]
struct Roots {
    types: Vec<CheckerTyId>,
    atoms: BTreeSet<Atom>,
}

impl Roots {
    fn symbol(&mut self, s: &Symbol) {
        self.types.extend(s.ty.map(|t| t.0));
        self.types.extend(
            s.type_param_constraints
                .iter()
                .chain(&s.type_param_defaults)
                .flatten()
                .map(|t| t.0),
        );
        self.atoms.insert(s.name);
        self.atoms.extend(s.doc);
        self.atoms.extend(s.type_params.iter().copied());
        self.atoms.extend(s.origin_module);
        self.atoms.extend(s.re_export_path.iter().copied());
        self.atoms.extend(s.original_name);
        self.atoms
            .extend(s.alias_node.iter().flat_map(|node| node.written_names()));
    }

    fn member(&mut self, m: &ClassMemberInfo) {
        self.types.push(m.ty.0);
        for child in &m.members {
            self.member(child);
        }
    }

    fn type_members(&mut self, tm: &TypeMembers) {
        for m in tm.classes.values() {
            self.member(m);
        }
        self.atoms.extend(tm.objects.keys().copied());
        for list in tm
            .interfaces
            .values()
            .chain(tm.objects.values())
            .chain(tm.enums.values())
            .chain(tm.namespaces.values())
            .chain(tm.flattened.values())
        {
            for m in list {
                self.member(m);
            }
        }
        for accessors in tm.getters.values().chain(tm.setters.values()) {
            self.types.extend(accessors.values().map(|t| t.0));
        }
    }

    fn bind(&mut self, bind: &BindResult) {
        for s in bind.arena.all() {
            self.symbol(s);
        }
        for id in 0..bind.scopes.len() {
            self.atoms
                .extend(bind.scopes.get(id).bindings.keys().copied());
        }
        self.type_members(&bind.type_members);
        for parent in bind
            .class_parents
            .values()
            .chain(bind.class_interfaces.values().flatten())
        {
            self.types.extend(parent.args.iter().map(|t| t.0));
        }
        for methods in bind.class_methods.values() {
            self.types.extend(methods.values().map(|t| t.0));
        }
        for fields in bind
            .sum_variant_fields
            .values()
            .flat_map(|variants| variants.values())
        {
            self.types.extend(fields.iter().map(|(_, t)| t.0));
        }
    }
}

impl PortableModule {
    pub(crate) fn from_live(
        exports: &crate::exports::ExportMap,
        bind: &BindResult,
        names: &AtomInterner,
        table: &CheckerTyTable,
    ) -> Self {
        let bind = project_for_importers(bind);
        let mut roots = Roots::default();
        for s in exports.values() {
            roots.symbol(s);
        }
        roots.bind(&bind);
        let types = table.slice(roots.types);
        roots.atoms.extend(types.atoms());
        let names = roots
            .atoms
            .iter()
            .filter_map(|a| names.try_resolve(*a))
            .map(Box::from)
            .collect();
        Self {
            exports: exports.clone(),
            bind,
            names,
            types,
        }
    }
}

fn injected_global(bind: &BindResult, symbol: &Symbol) -> bool {
    symbol
        .origin_module
        .and_then(|origin| bind.interner.try_resolve(origin))
        .is_some_and(|origin| {
            matches!(
                vn_core::ModuleId::from_canonical_str(origin),
                vn_core::ModuleId::Core(_)
            ) && origin != bind.source_file.as_ref()
        })
}

struct Projection<'b> {
    bind: &'b BindResult,
    arena: SymbolArena,
    scopes: ScopeArena,
    symbols: rustc_hash::FxHashMap<SymbolId, SymbolId>,
    kept_scopes: rustc_hash::FxHashMap<ScopeId, ScopeId>,
}

impl Projection<'_> {
    fn keep(&mut self, id: SymbolId) -> SymbolId {
        let bind = self.bind;
        *self
            .symbols
            .entry(id)
            .or_insert_with(|| self.arena.push(bind.arena.get(id).clone()))
    }

    fn keep_scope(&mut self, id: ScopeId) -> ScopeId {
        if let Some(kept) = self.kept_scopes.get(&id) {
            return *kept;
        }
        let bind = self.bind;
        let source = bind.scopes.get(id);
        let own = |id: &SymbolId| !injected_global(bind, bind.arena.get(*id));
        let parent = source.parent.map(|parent| self.keep_scope(parent));
        let mut scope = CheckerScope::new(source.kind, parent);
        scope.ordered = source
            .ordered
            .iter()
            .filter(|id| own(id))
            .map(|&id| self.keep(id))
            .collect();
        let mut bindings: Vec<_> = source.bindings.iter().filter(|(_, id)| own(id)).collect();
        bindings.sort_by_key(|(atom, _)| **atom);
        for (atom, &id) in bindings {
            let id = self.keep(id);
            scope.bindings.insert(*atom, id);
        }
        let kept = self.scopes.push(scope);
        self.kept_scopes.insert(id, kept);
        kept
    }

    fn is_importable(&self, id: ScopeId) -> bool {
        let scope = self.bind.scopes.get(id);
        match scope.kind {
            ScopeKind::Global => true,
            ScopeKind::Namespace => scope.parent.is_none_or(|parent| self.is_importable(parent)),
            ScopeKind::Function | ScopeKind::Block | ScopeKind::Class | ScopeKind::Interface => {
                false
            }
        }
    }

    fn keep_alias_scopes(&mut self) {
        let mut at = 0;
        while at < self.arena.all().len() {
            let symbol = self.arena.get(at);
            if symbol.is_generic_alias() && self.bind.declares(symbol) {
                let declared_at = symbol.alias_scope;
                if self.is_importable(declared_at) {
                    let kept = self.keep_scope(declared_at);
                    self.arena.get_mut(at).alias_scope = kept;
                } else {
                    self.arena.get_mut(at).alias_node = None;
                }
            }
            at += 1;
        }
    }
}

fn project_for_importers(bind: &BindResult) -> BindResult {
    let mut kept = Projection {
        bind,
        arena: SymbolArena::default(),
        scopes: ScopeArena::default(),
        symbols: rustc_hash::FxHashMap::default(),
        kept_scopes: rustc_hash::FxHashMap::default(),
    };
    let global_scope = kept.keep_scope(bind.global_scope);
    let mut declared: Vec<_> = bind.type_symbols.iter().collect();
    declared.sort_by(|a, b| a.0.cmp(b.0));
    let type_symbols = declared
        .into_iter()
        .map(|(name, &id)| (name.clone(), kept.keep(id)))
        .collect();
    kept.keep_alias_scopes();

    let mut projected = bind.clone();
    projected.arena = kept.arena;
    projected.type_symbols = type_symbols;
    projected.scopes = kept.scopes;
    projected.global_scope = global_scope;
    freeze_member_effects(bind, &mut projected.type_members);
    projected
}

fn freeze_member_effects(bind: &BindResult, tm: &mut TypeMembers) {
    fn freeze(arena: &crate::symbol::SymbolArena, m: &mut ClassMemberInfo) {
        m.backfill_effects(arena);
        m.symbol_id = None;
        m.members.iter_mut().for_each(|m| freeze(arena, m));
    }
    tm.classes.values_mut().for_each(|m| freeze(&bind.arena, m));
    for list in tm
        .interfaces
        .values_mut()
        .chain(tm.objects.values_mut())
        .chain(tm.enums.values_mut())
        .chain(tm.namespaces.values_mut())
        .chain(tm.flattened.values_mut())
    {
        list.iter_mut().for_each(|m| freeze(&bind.arena, m));
    }
}

impl PortableCore {
    pub(crate) fn from_live(
        exports: &crate::cores::CoreExports,
        members: &crate::cores::CoreMembers,
    ) -> Self {
        let mut table = (*exports.table).clone();
        table.absorb(&members.table);
        let slice = table.slice_all();
        let names = table.names().texts().into_iter().map(Box::from).collect();
        Self {
            symbols: exports.symbols.clone(),
            extensions: exports.extensions.clone(),
            class_methods: members.class_methods.clone(),
            types: members.types.clone(),
            class_parents: members.class_parents.clone(),
            class_type_params: members.class_type_params.clone(),
            names,
            table: slice,
        }
    }
}
