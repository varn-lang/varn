use super::graph::ModuleGraph;
use std::sync::Arc;
use vn_core::ModuleId;
use vn_modules::artifact::Identity;

pub struct ModuleResolver {
    identity: Identity,
    pub(super) loader: vn_modules::loader::ModuleRegistry,
    pub(super) graph: parking_lot::Mutex<ModuleGraph>,

    pub(super) in_flight: parking_lot::Mutex<rustc_hash::FxHashSet<String>>,
    pub(super) syntax_failures:
        parking_lot::Mutex<rustc_hash::FxHashMap<String, Arc<vn_sem::resolver::SyntaxFailure>>>,
    binding: parking_lot::ReentrantMutex<()>,

    pub(super) core_exports: parking_lot::Mutex<Option<Arc<vn_sem::cores::CoreExports>>>,
    pub(super) core_members: parking_lot::Mutex<Option<Arc<vn_sem::cores::CoreMembers>>>,
}

impl ModuleResolver {
    pub fn new(identity: Identity) -> Self {
        Self::with_registry(identity, vn_modules::loader::default_registry())
    }

    pub fn with_registry(identity: Identity, loader: vn_modules::loader::ModuleRegistry) -> Self {
        Self {
            identity,
            loader,
            graph: parking_lot::Mutex::default(),
            in_flight: parking_lot::Mutex::default(),
            syntax_failures: parking_lot::Mutex::default(),
            binding: parking_lot::ReentrantMutex::new(()),
            core_exports: parking_lot::Mutex::default(),
            core_members: parking_lot::Mutex::default(),
        }
    }

    pub(crate) fn identity(&self) -> Identity {
        self.identity
    }

    pub(super) fn bind_guard(&self) -> parking_lot::ReentrantMutexGuard<'_, ()> {
        self.binding.lock()
    }

    pub(super) fn load_source(&self, id: &ModuleId) -> Option<vn_modules::loader::ModuleSource> {
        use vn_modules::loader::ModuleLoader;
        self.loader.source(id).ok()
    }

    pub fn invalidate(&self, id: &ModuleId) {
        let cleared = self.graph.lock().invalidate(id);
        let mut failures = self.syntax_failures.lock();
        for key in &cleared {
            failures.remove(key);
        }
    }

    pub fn clear(&self) {
        self.graph.lock().clear();
        *self.core_exports.lock() = None;
        *self.core_members.lock() = None;
    }
}
