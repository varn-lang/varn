use dashmap::DashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use vn_sem::output::Interrupt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FileId(pub u32);

impl FileId {
    pub const NULL: FileId = FileId(u32::MAX);
}

#[derive(Default)]
pub struct FileInterner {
    map: DashMap<String, FileId>,
    vec: RwLock<Vec<String>>,
}

impl FileInterner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn intern(&self, uri: &str) -> FileId {
        if let Some(id) = self.map.get(uri) {
            return *id.value();
        }

        let mut vec = self.vec.write().unwrap_or_else(|e| e.into_inner());

        if let Some(id) = self.map.get(uri) {
            return *id.value();
        }

        let id = FileId(vec.len() as u32);
        vec.push(uri.to_string());
        self.map.insert(uri.to_string(), id);
        id
    }

    pub fn get(&self, uri: &str) -> Option<FileId> {
        self.map.get(uri).map(|r| *r.value())
    }

    pub fn lookup(&self, id: FileId) -> Option<String> {
        let vec = self.vec.read().unwrap_or_else(|e| e.into_inner());
        vec.get(id.0 as usize).cloned()
    }
}

pub struct Database {
    interner: FileInterner,
    revision: AtomicU64,
    sources: DashMap<FileId, (u64, Arc<str>)>,
    interrupts: DashMap<FileId, Interrupt>,
}

impl Database {
    pub fn new() -> Self {
        Self {
            interner: FileInterner::new(),
            revision: AtomicU64::new(1),
            sources: DashMap::new(),
            interrupts: DashMap::new(),
        }
    }

    pub fn intern(&self, uri: &str) -> FileId {
        self.interner.intern(uri)
    }

    pub fn lookup(&self, id: FileId) -> Option<String> {
        self.interner.lookup(id)
    }

    pub fn file_id(&self, uri: &str) -> Option<FileId> {
        self.interner.get(uri)
    }

    pub fn set_source(&self, file_id: FileId, source: &str) -> (u64, Interrupt) {
        let rev = self.revision.fetch_add(1, Ordering::SeqCst) + 1;
        self.sources.insert(file_id, (rev, Arc::from(source)));

        if let Some(old_token) = self.interrupts.get(&file_id) {
            old_token.request();
        }

        let new_token = Interrupt::default();
        self.interrupts.insert(file_id, new_token.clone());
        (rev, new_token)
    }

    pub fn interrupt_of(&self, file_id: FileId) -> Interrupt {
        self.interrupts
            .get(&file_id)
            .map(|r| r.value().clone())
            .unwrap_or_default()
    }

    pub fn supersede(&self, uri: &str) {
        if let Some(file_id) = self.file_id(uri)
            && let Some(running) = self.interrupts.get(&file_id)
        {
            running.request();
        }
    }

    pub fn forget(&self, file_id: FileId) {
        self.sources.remove(&file_id);
        if let Some((_, token)) = self.interrupts.remove(&file_id) {
            token.request();
        }
    }

    pub fn get_source(&self, file_id: FileId) -> Option<(u64, Arc<str>)> {
        self.sources.get(&file_id).map(|r| r.value().clone())
    }
}

impl Default for Database {
    fn default() -> Self {
        Self::new()
    }
}
