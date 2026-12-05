#![allow(clippy::arc_with_non_send_sync)]

pub mod revision;
pub mod std_sources;
use crate::db::{Database, FileId};
use crate::document::DocumentState;
use crate::index::ProjectIndex;
use crate::pipeline::{run_pipeline, Depth};
use crate::query::exports::{ExportedSymbol, ModuleExports};
use dashmap::{DashMap, DashSet};
use std::sync::{Arc, RwLock};
use vn_pipeline::ModuleResolver;
use vn_pipeline::{Anchor, PipelineError, Session};
use vn_sem::output::Interrupt;

pub use revision::{Cached, Revision};

pub struct Workspace {
    files: DashMap<String, Arc<DocumentState>>,
    stale: DashSet<String>,
    provisional: DashSet<String>,
    exports: DashMap<FileId, ModuleExports>,
    pub db: Arc<Database>,
    pub index: RwLock<ProjectIndex>,
    revision: RwLock<Revision>,
    session: Session,
}

impl Workspace {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            files: DashMap::new(),
            stale: DashSet::new(),
            provisional: DashSet::new(),
            exports: DashMap::new(),
            db,
            index: RwLock::new(ProjectIndex::new()),
            revision: RwLock::new(Revision::new()),
            session: Session::detached(),
        }
    }

    pub fn reopen(&mut self, anchor: Anchor<'_>) -> Result<(), PipelineError> {
        self.session = Session::open(anchor)?;
        Ok(())
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn resolver(&self) -> &ModuleResolver {
        self.session.resolver()
    }

    pub fn invalidate(&self, id: &vn_core::ModuleId) {
        self.session.resolver().invalidate(id);
    }

    pub fn open_file(&self, uri: &str, source: &str) -> Interrupt {
        let file_id = self.db.intern(uri);
        self.db.set_source(file_id, source).1
    }

    pub fn edit_file(&self, uri: &str, edit: impl FnOnce(&mut String)) -> Option<Interrupt> {
        let mut source = self.source_of(uri)?.as_ref().to_owned();
        edit(&mut source);
        Some(self.open_file(uri, &source))
    }

    pub fn source_of(&self, uri: &str) -> Option<Arc<str>> {
        let file_id = self.db.file_id(uri)?;
        self.db.get_source(file_id).map(|(_, text)| text)
    }

    pub fn is_open(&self, uri: &str) -> bool {
        self.source_of(uri).is_some()
    }

    pub fn current(&self, uri: &str) -> Option<Arc<DocumentState>> {
        if let Some(source) = self.source_of(uri) {
            let stale = self.stale.remove(uri).is_some();
            let up_to_date = !stale
                && self
                    .files
                    .get(uri)
                    .is_some_and(|state| state.source == *source);
            if !up_to_date && !self.analyze(uri, source.as_ref().to_owned()) && stale {
                self.stale.insert(uri.to_owned());
            }
        }
        self.get(uri)
    }

    pub fn highlight(&self, uri: &str) -> Option<Arc<DocumentState>> {
        let Some(source) = self.source_of(uri) else {
            return self.get(uri);
        };
        if !self.stale.contains(uri)
            && let Some(state) = self.get(uri)
            && state.source == *source
        {
            return Some(state);
        }
        self.provisional.insert(uri.to_owned());
        Some(Arc::new(run_pipeline(
            source.as_ref().to_owned(),
            uri.to_owned(),
            self.session(),
            Depth::Outline,
            &Interrupt::default(),
        )))
    }

    pub fn take_provisional(&self, uri: &str) -> bool {
        self.provisional.remove(uri).is_some()
    }

    pub fn documents(&self) -> Vec<(String, Arc<DocumentState>)> {
        let mut uris: Vec<String> = self.files.iter().map(|e| e.key().clone()).collect();
        uris.sort();
        uris.into_iter()
            .filter_map(|uri| self.current(&uri).map(|state| (uri, state)))
            .collect()
    }

    fn analyze(&self, uri: &str, source: String) -> bool {
        self.invalidate(&Self::module_id_of(uri));
        let file_id = self.db.intern(uri);
        let interrupt = self.db.interrupt_of(file_id);
        let state = Arc::new(run_pipeline(
            source,
            uri.to_owned(),
            self.session(),
            Depth::Checked,
            &interrupt,
        ));
        if interrupt.is_requested() {
            self.invalidate(&Self::module_id_of(uri));
            return false;
        }

        let current_exports = extract_exports(&state);
        let exports_changed = match self.exports.get(&file_id) {
            Some(prev) => !current_exports.is_unchanged_from(prev.value()),
            None => true,
        };
        self.exports.insert(file_id, current_exports);

        {
            let mut idx = self.index.write().unwrap_or_else(|e| e.into_inner());
            if exports_changed {
                for dependent in idx.dependents_of(uri) {
                    if dependent != uri && self.files.contains_key(dependent) {
                        self.stale.insert(dependent.to_owned());
                    }
                }
            }
            idx.update_file(uri, &state);
        }
        self.files.insert(uri.to_owned(), state);

        let mut rev = self.revision.write().unwrap_or_else(|e| e.into_inner());
        rev.bump();
        true
    }

    fn module_id_of(uri: &str) -> vn_core::ModuleId {
        let path = crate::document::uri_to_path(uri);
        let canonical = vn_modules::canonical_or_original(std::path::Path::new(&path));
        vn_core::ModuleId::local_str(&canonical)
    }

    pub fn index_file(&self, uri: String, source: String) {
        if self.is_open(&uri) {
            return;
        }
        self.invalidate(&Self::module_id_of(&uri));
        let state = run_pipeline(
            source,
            uri.clone(),
            self.session(),
            Depth::Outline,
            &Interrupt::default(),
        );
        let mut idx = self.index.write().unwrap_or_else(|e| e.into_inner());
        idx.update_file(&uri, &state);
    }

    pub fn export_type(&self, uri: &str, name: &str) -> Option<String> {
        let source = match self.source_of(uri) {
            Some(open) => open.as_ref().to_owned(),
            None => std::fs::read_to_string(crate::document::uri_to_path(uri)).ok()?,
        };
        let state = run_pipeline(
            source,
            uri.to_owned(),
            self.session(),
            Depth::Checked,
            &Interrupt::default(),
        );
        state
            .symbols()
            .find(|s| s.name() == name && s.origin().is_none())
            .map(|s| s.type_str())
            .filter(|ty| !ty.is_empty())
    }

    pub fn close_file(&self, uri: &str) {
        if let Some(file_id) = self.db.file_id(uri) {
            self.db.forget(file_id);
            self.exports.remove(&file_id);
        }
        self.stale.remove(uri);
        self.provisional.remove(uri);
        self.files.remove(uri);
    }

    pub fn remove_file(&self, uri: &str) {
        self.invalidate(&Self::module_id_of(uri));
        self.close_file(uri);
        let mut idx = self.index.write().unwrap_or_else(|e| e.into_inner());
        idx.remove_file(uri);
    }

    pub fn get(&self, uri: &str) -> Option<Arc<DocumentState>> {
        self.files.get(uri).map(|r| Arc::clone(r.value()))
    }

    pub fn iter(&self) -> dashmap::iter::Iter<'_, String, Arc<DocumentState>> {
        self.files.iter()
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    pub fn revision(&self) -> u32 {
        self.revision
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .current()
    }
}

fn extract_exports(state: &DocumentState) -> ModuleExports {
    let mut exported_symbols = Vec::new();
    for sym in state.symbols() {
        if !sym.is_from_stdlib() {
            exported_symbols.push(ExportedSymbol {
                name: sym.name().to_owned(),
                kind_str: format!("{:?}", sym.kind()),
                signature_str: format!("{}: {}", sym.type_str(), sym.params_str()),
            });
        }
    }
    ModuleExports::build(exported_symbols)
}
