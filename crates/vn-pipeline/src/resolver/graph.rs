use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::ModuleId;
use vn_sem::bind::BindResult;
use vn_sem::exports::ExportMap;

fn is_image_module(key: &str) -> bool {
    vn_core::ModuleKind::Core.owns(key) || vn_core::ModuleKind::Stdlib.owns(key)
}

pub struct SourceStamp {
    pub digest: u64,
    pub imports: Vec<String>,
}

#[derive(Default)]
pub struct ModuleGraph {
    stamps: FxHashMap<String, Arc<SourceStamp>>,

    binds: FxHashMap<String, Arc<BindResult>>,
    exports: FxHashMap<String, Arc<ExportMap>>,
    programs: FxHashMap<String, Arc<vn_core::ast::Program>>,

    arenas: FxHashMap<String, Arc<vn_core::ast::AstArena>>,

    resolved_paths: FxHashMap<(String, String), String>,

    reverse_deps: FxHashMap<String, rustc_hash::FxHashSet<String>>,
}

impl ModuleGraph {
    pub fn stamp(&self, key: &str) -> Option<Arc<SourceStamp>> {
        self.stamps.get(key).map(Arc::clone)
    }

    pub fn insert_stamp(&mut self, key: String, stamp: Arc<SourceStamp>) {
        self.stamps.insert(key, stamp);
    }

    pub fn bind(&self, key: &str) -> Option<Arc<BindResult>> {
        self.binds.get(key).map(Arc::clone)
    }

    pub fn insert_bind(&mut self, key: String, bind: Arc<BindResult>) {
        self.record_bind_deps(&key, &bind);
        self.binds.entry(key).or_insert(bind);
    }

    pub fn replace_bind(&mut self, key: String, bind: Arc<BindResult>) {
        self.record_bind_deps(&key, &bind);
        self.binds.insert(key, bind);
    }

    fn record_bind_deps(&mut self, importer: &str, bind: &BindResult) {
        for imported in &bind.deps {
            self.record_dep(importer, imported);
        }
    }

    pub fn exports(&self, key: &str) -> Option<Arc<ExportMap>> {
        self.exports.get(key).map(Arc::clone)
    }

    pub fn insert_exports(&mut self, key: String, exports: Arc<ExportMap>) {
        self.exports.insert(key, exports);
    }

    pub fn program(&self, key: &str) -> Option<Arc<vn_core::ast::Program>> {
        self.programs.get(key).map(Arc::clone)
    }

    pub fn insert_program(&mut self, key: String, program: Arc<vn_core::ast::Program>) {
        self.programs.entry(key).or_insert(program);
    }

    pub fn arena(&self, key: &str) -> Option<Arc<vn_core::ast::AstArena>> {
        self.arenas.get(key).map(Arc::clone)
    }

    pub fn insert_arena(&mut self, key: String, arena: Arc<vn_core::ast::AstArena>) {
        self.arenas.entry(key).or_insert(arena);
    }

    pub fn resolved_path(&self, base_dir: &str, specifier: &str) -> Option<String> {
        self.resolved_paths
            .get(&(base_dir.to_owned(), specifier.to_owned()))
            .cloned()
    }

    pub fn insert_resolved_path(&mut self, base_dir: String, specifier: String, abs: String) {
        self.resolved_paths.insert((base_dir, specifier), abs);
    }

    pub fn record_dep(&mut self, importer: &str, imported: &str) {
        self.reverse_deps
            .entry(imported.to_owned())
            .or_default()
            .insert(importer.to_owned());
    }

    pub fn invalidate(&mut self, id: &ModuleId) -> Vec<String> {
        let key = id.as_str();
        let mut to_clear = Vec::new();
        let mut visited = rustc_hash::FxHashSet::default();
        let mut queue = vec![key.clone()];

        while let Some(k) = queue.pop() {
            if !visited.insert(k.clone()) {
                continue;
            }
            if let Some(deps) = self.reverse_deps.get(&k) {
                queue.extend(deps.iter().cloned());
            }
            to_clear.push(k);
        }

        for k in &to_clear {
            self.binds.remove(k);
            self.exports.remove(k);
            self.programs.remove(k);
            self.arenas.remove(k);
            self.stamps.remove(k);
        }
        self.resolved_paths.retain(|_, v| !to_clear.contains(v));
        to_clear
    }

    pub fn evict_heavy(&mut self) -> (usize, usize, usize) {
        let binds_before = self.binds.len();
        self.binds.retain(|key, _| is_image_module(key));
        self.exports.retain(|key, _| is_image_module(key));
        let counts = (
            binds_before - self.binds.len(),
            self.programs.len(),
            self.arenas.len(),
        );
        self.programs.clear();
        self.arenas.clear();
        counts
    }

    pub fn heavy_stats(&self) -> (usize, usize, usize, usize) {
        (
            self.binds.len(),
            self.programs.len(),
            self.arenas.len(),
            self.exports.len(),
        )
    }

    pub fn clear(&mut self) {
        self.binds.clear();
        self.exports.clear();
        self.programs.clear();
        self.arenas.clear();
        self.stamps.clear();
        self.resolved_paths.clear();
        self.reverse_deps.clear();
    }
}
