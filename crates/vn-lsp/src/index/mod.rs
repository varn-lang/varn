pub mod builder;
use crate::db::module_path;
use crate::document::DocumentState;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use vn_sem::symbol::SymbolKind;

#[derive(Debug, Clone)]
pub struct ExportEntry {
    pub name: String,
    pub name_lower: String,
    pub kind: SymbolKind,

    pub uri: Arc<str>,

    pub parent: Option<Arc<str>>,
    pub line: u32,
    pub col: u32,
    pub doc: Option<String>,
}

pub struct ProjectIndex {
    pub module_exports: BTreeMap<String, Vec<Arc<ExportEntry>>>,
    pub name_index: BTreeMap<String, Vec<Arc<ExportEntry>>>,
    pub reverse_deps: BTreeMap<String, BTreeSet<String>>,
}

impl ProjectIndex {
    pub fn new() -> Self {
        Self {
            module_exports: BTreeMap::new(),
            name_index: BTreeMap::new(),
            reverse_deps: BTreeMap::new(),
        }
    }

    pub fn update_file(&mut self, uri: &str, state: &DocumentState) {
        self.unindex(uri);
        builder::index_file(self, uri, state);
    }

    pub fn remove_file(&mut self, uri: &str) {
        self.unindex(uri);
        self.reverse_deps.remove(&module_path(uri));
    }

    fn unindex(&mut self, uri: &str) {
        let Some(entries) = self.module_exports.remove(uri) else {
            return;
        };
        let names: BTreeSet<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        for name in names {
            if let Some(defs) = self.name_index.get_mut(name) {
                defs.retain(|e| e.uri.as_ref() != uri);
                if defs.is_empty() {
                    self.name_index.remove(name);
                }
            }
        }
        let importer = module_path(uri);
        for dependents in self.reverse_deps.values_mut() {
            dependents.remove(&importer);
        }
    }

    pub fn definitions_of(&self, name: &str) -> &[Arc<ExportEntry>] {
        self.name_index.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn importers_of(&self, module: &str) -> impl Iterator<Item = &str> {
        self.reverse_deps
            .get(module)
            .into_iter()
            .flat_map(|s| s.iter().map(String::as_str))
    }

    pub fn dependents_of(&self, module: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut queue = vec![module.to_owned()];
        while let Some(next) = queue.pop() {
            for importer in self.importers_of(&next) {
                if importer != module && found.insert(importer.to_owned()) {
                    queue.push(importer.to_owned());
                }
            }
        }
        found
    }
}

impl Default for ProjectIndex {
    fn default() -> Self {
        Self::new()
    }
}
