use std::path::{Path, PathBuf};

pub const STD_DIR_NAME: &str = "std";

pub const STD_EMBEDDED_SENTINEL: &str = "@embedded";

#[derive(Debug, Clone)]
pub enum StdSource {
    SourceTree(PathBuf),

    Embedded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdProvenance {
    ProjectOverride,
    Env,

    DevCheckout,

    Embedded,
}

pub fn classify(path: &Path) -> Option<StdSource> {
    path.join("math/mod.vn")
        .is_file()
        .then(|| StdSource::SourceTree(path.to_path_buf()))
}

pub fn project_tree(project: &crate::project::Project) -> Option<PathBuf> {
    project.manifest.std.as_ref().map(|rel| {
        let path = PathBuf::from(rel);
        if path.is_absolute() {
            path
        } else {
            project.root.join(path)
        }
    })
}

pub fn resolve(project_std: Option<&Path>, env: Option<&str>) -> (StdSource, StdProvenance) {
    if let Some(source) = project_std.and_then(classify) {
        return (source, StdProvenance::ProjectOverride);
    }
    if let Some(value) = env {
        if value == STD_EMBEDDED_SENTINEL {
            return (StdSource::Embedded, StdProvenance::Env);
        }
        if let Some(source) = classify(Path::new(value)) {
            return (source, StdProvenance::Env);
        }
    }
    if let Some(source) = dev_checkout_std() {
        return (source, StdProvenance::DevCheckout);
    }
    (StdSource::Embedded, StdProvenance::Embedded)
}

fn dev_checkout_std() -> Option<StdSource> {
    let exe = std::env::current_exe().ok()?;
    find_dev_std_from(&exe)
}

fn find_dev_std_from(start: &Path) -> Option<StdSource> {
    start
        .ancestors()
        .find_map(|dir| classify(&dir.join(STD_DIR_NAME)))
}

pub struct TreeModule {
    pub id: String,
    pub path: String,
    pub len: u64,
    pub modified_ns: u64,
}

pub fn tree_modules(root: &Path) -> Vec<TreeModule> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<TreeModule>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let p = entry.path();
            if meta.is_dir() {
                walk(base, &p, out);
                continue;
            }
            if p.extension().is_none_or(|e| e != vn_core::file_ext::SOURCE) {
                continue;
            }
            let Ok(rel) = p.strip_prefix(base) else {
                continue;
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            let stem = rel
                .strip_suffix(vn_core::file_ext::SOURCE_SUFFIX)
                .map(|stem| stem.strip_suffix("/mod").unwrap_or(stem))
                .unwrap_or(&rel);
            out.push(TreeModule {
                id: format!("{}{stem}", vn_core::ModuleKind::Stdlib.prefix()),
                path: rel.clone(),
                len: meta.len(),
                modified_ns: meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(u64::MAX, |d| d.as_nanos() as u64),
            });
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}
