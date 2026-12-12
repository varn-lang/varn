use super::graph::ModuleGraph;
use std::sync::Arc;
use vn_core::ModuleId;
use vn_modules::artifact::Identity;
use vn_modules::library::Distribution;

pub struct ModuleResolver {
    distribution: Distribution,
    pub(super) sealing: Option<Sealing>,
    pub(super) loader: vn_modules::loader::ModuleRegistry,
    pub(super) graph: parking_lot::Mutex<ModuleGraph>,

    pub(super) in_flight: parking_lot::Mutex<rustc_hash::FxHashSet<String>>,
    pub(super) syntax_failures:
        parking_lot::Mutex<rustc_hash::FxHashMap<String, Arc<vn_sem::resolver::SyntaxFailure>>>,
    binding: parking_lot::ReentrantMutex<()>,

    pub(super) core_exports: parking_lot::Mutex<Option<Arc<vn_sem::cores::CoreExports>>>,
    pub(super) core_members: parking_lot::Mutex<Option<Arc<vn_sem::cores::CoreMembers>>>,
}

#[derive(Default)]
pub(super) struct Sealing {
    analyses: parking_lot::Mutex<rustc_hash::FxHashMap<String, Arc<CheckedModule>>>,
    unchanged: parking_lot::Mutex<rustc_hash::FxHashMap<String, &'static [u8]>>,
}

impl Sealing {
    pub(super) fn keep(&self, key: String, analysis: Arc<CheckedModule>) {
        self.analyses.lock().insert(key, analysis);
    }

    fn take(&self, key: &str) -> Option<Arc<CheckedModule>> {
        self.analyses.lock().remove(key)
    }
}

pub(crate) struct CheckedModule {
    pub(crate) program: Arc<vn_core::ast::Program>,
    pub(crate) arena: Arc<vn_core::ast::AstArena>,
    pub(crate) check: vn_sem::output::CheckResult,
}

impl ModuleResolver {
    pub(crate) fn hermetic(distribution: Distribution) -> Self {
        Self {
            sealing: Some(Sealing::default()),
            ..Self::new(distribution)
        }
    }

    pub(super) fn is_sealing(&self) -> bool {
        self.sealing.is_some()
    }

    pub(crate) fn reuse_interface(&self, key: &str, interface: &'static [u8]) {
        if let Some(sealing) = &self.sealing {
            sealing.unchanged.lock().insert(key.to_owned(), interface);
        }
    }

    pub(super) fn unchanged_interface(&self, key: &str) -> Option<&'static [u8]> {
        self.sealing.as_ref()?.unchanged.lock().get(key).copied()
    }

    pub(crate) fn take_analysis(&self, key: &str) -> Option<Arc<CheckedModule>> {
        self.sealing.as_ref()?.take(key)
    }

    pub fn new(distribution: Distribution) -> Self {
        let registry = vn_modules::loader::default_registry(Arc::clone(&distribution.library));
        Self::with_registry(distribution, registry)
    }

    pub fn with_registry(
        distribution: Distribution,
        loader: vn_modules::loader::ModuleRegistry,
    ) -> Self {
        Self {
            distribution,
            sealing: None,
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
        self.distribution.toolchain.frontend
    }

    pub fn shared_library(&self) -> Arc<vn_modules::library::Library> {
        Arc::clone(&self.distribution.library)
    }

    pub(crate) fn library_of_distribution(&self) -> &vn_modules::library::Library {
        &self.distribution.library
    }

    pub fn read_text(&self, canonical: &str) -> Result<Arc<str>, vn_modules::loader::LoadError> {
        use vn_modules::loader::ModuleLoader;
        vn_modules::loader::default_registry(self.shared_library())
            .source(&ModuleId::from_canonical_str(canonical))
            .map(|source| source.text)
    }

    pub(super) fn bind_guard(&self) -> parking_lot::ReentrantMutexGuard<'_, ()> {
        self.binding.lock()
    }

    pub(super) fn load_source(&self, id: &ModuleId) -> Option<vn_modules::loader::ModuleSource> {
        use vn_modules::loader::ModuleLoader;
        self.loader.source(id).ok()
    }

    pub(super) fn core_from_snapshot(
        &self,
    ) -> Option<(
        Arc<vn_sem::cores::CoreExports>,
        Arc<vn_sem::cores::CoreMembers>,
    )> {
        let bytes = vn_sem::resolver::ImportResolver::library(self).core_snapshot()?;
        match vn_sem::cores::decode_core_snapshot(bytes) {
            Ok((exports, members)) => {
                let (exports, members) = (Arc::new(exports), Arc::new(members));
                *self.core_exports.lock() = Some(Arc::clone(&exports));
                *self.core_members.lock() = Some(Arc::clone(&members));
                Some((exports, members))
            }
            Err(reason) => {
                eprintln!("[Varn] {reason}");
                None
            }
        }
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
