#![allow(clippy::arc_with_non_send_sync)]

pub mod revision;
pub mod std_sources;
use crate::db::{module_path, Buffer, Documents, Overlay};
use crate::document::DocumentState;
use crate::index::ProjectIndex;
use crate::pipeline::{run_pipeline, Depth};
use dashmap::{DashMap, DashSet};
use std::sync::{Arc, RwLock};
use vn_modules::library::Distribution;
use vn_pipeline::ModuleResolver;
use vn_pipeline::{Anchor, PipelineError, Session};
use vn_sem::output::Interrupt;

pub use revision::{Cached, Revision};

pub struct Workspace {
    files: DashMap<String, Arc<DocumentState>>,
    stale: DashSet<String>,
    unannounced: DashSet<String>,
    documents: Arc<Documents>,
    pub index: RwLock<ProjectIndex>,
    revision: RwLock<Revision>,
    session: Session,
}

impl Workspace {
    pub fn new(distribution: Distribution, documents: Arc<Documents>) -> Self {
        Self {
            files: DashMap::new(),
            stale: DashSet::new(),
            unannounced: DashSet::new(),
            session: Session::detached(distribution)
                .overlaid(Box::new(Overlay(Arc::clone(&documents)))),
            documents,
            index: RwLock::new(ProjectIndex::new()),
            revision: RwLock::new(Revision::new()),
        }
    }

    pub fn reopen(&mut self, anchor: Anchor<'_>) -> Result<(), PipelineError> {
        let overlay = Overlay(Arc::clone(&self.documents));
        self.session =
            Session::open(self.session.distribution().clone(), anchor)?.overlaid(Box::new(overlay));
        Ok(())
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn resolver(&self) -> &ModuleResolver {
        self.session.resolver()
    }

    pub fn invalidate(&self, uri: &str) {
        let id = vn_core::ModuleId::local_str(&module_path(uri));
        self.session.resolver().invalidate(&id);
    }

    fn outdate_dependents(&self, uri: &str) {
        let dependents = self
            .index
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .dependents_of(&module_path(uri));
        for open in dependents
            .iter()
            .filter_map(|module| self.documents.uri_of(module))
        {
            self.stale.insert(open.clone());
            self.unannounced.insert(open);
        }
    }

    pub fn take_outdated(&self) -> Vec<String> {
        let mut outdated: Vec<String> = self.unannounced.iter().map(|uri| uri.clone()).collect();
        outdated.sort();
        self.unannounced.clear();
        outdated
    }

    pub fn source_of(&self, uri: &str) -> Option<Arc<str>> {
        self.documents.text(uri)
    }

    pub fn open_uri(&self, module: &str) -> Option<String> {
        self.documents.uri_of(module)
    }

    pub fn is_open(&self, uri: &str) -> bool {
        self.documents.snapshot(uri).is_some()
    }

    pub fn current(&self, uri: &str) -> Option<Arc<DocumentState>> {
        if let Some(buffer) = self.documents.snapshot(uri) {
            let stale = self.stale.remove(uri).is_some();
            let up_to_date = !stale
                && self
                    .files
                    .get(uri)
                    .is_some_and(|state| state.source == *buffer.text);
            if !up_to_date && !self.analyze(uri, buffer) && stale {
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
        Some(Arc::new(run_pipeline(
            source.as_ref().to_owned(),
            uri.to_owned(),
            self.session(),
            Depth::Outline,
            &Interrupt::default(),
        )))
    }

    pub fn analyzed(&self) -> Vec<(String, Arc<DocumentState>)> {
        let mut uris: Vec<String> = self.files.iter().map(|e| e.key().clone()).collect();
        uris.sort();
        uris.into_iter()
            .filter_map(|uri| self.current(&uri).map(|state| (uri, state)))
            .collect()
    }

    fn analyze(&self, uri: &str, buffer: Buffer) -> bool {
        self.invalidate(uri);
        let Buffer { text, interrupt } = buffer;
        let state = Arc::new(run_pipeline(
            text.as_ref().to_owned(),
            uri.to_owned(),
            self.session(),
            Depth::Checked,
            &interrupt,
        ));
        if interrupt.is_requested() {
            self.invalidate(uri);
            return false;
        }

        let changed = self
            .files
            .get(uri)
            .is_none_or(|previous| previous.source != state.source);
        self.index
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .update_file(uri, &state);
        if changed {
            self.outdate_dependents(uri);
        }
        self.files.insert(uri.to_owned(), state);

        let mut rev = self.revision.write().unwrap_or_else(|e| e.into_inner());
        rev.bump();
        true
    }

    pub fn reload_file(&self, uri: String, source: String) {
        if self.is_open(&uri) {
            return;
        }
        self.invalidate(&uri);
        self.index_file(uri.clone(), source);
        self.outdate_dependents(&uri);
    }

    pub fn index_file(&self, uri: String, source: String) {
        if self.is_open(&uri) {
            return;
        }
        let state = run_pipeline(
            source,
            uri.clone(),
            self.session(),
            Depth::Outline,
            &Interrupt::default(),
        );
        self.index
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .update_file(&uri, &state);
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
        self.forget_state(uri);
        match std::fs::read_to_string(crate::document::uri_to_path(uri)) {
            Ok(saved) => self.reload_file(uri.to_owned(), saved),
            Err(_) => self.remove_file(uri),
        }
    }

    pub fn remove_file(&self, uri: &str) {
        self.invalidate(uri);
        self.outdate_dependents(uri);
        self.forget_state(uri);
        let mut idx = self.index.write().unwrap_or_else(|e| e.into_inner());
        idx.remove_file(uri);
    }

    fn forget_state(&self, uri: &str) {
        self.stale.remove(uri);
        self.unannounced.remove(uri);
        self.files.remove(uri);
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
