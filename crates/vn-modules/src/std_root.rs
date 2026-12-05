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

static PROJECT_STD: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();

pub fn pin_project(project: &crate::project::Project) {
    let tree = project.manifest.std.as_ref().map(|rel| {
        let p = PathBuf::from(rel);
        if p.is_absolute() {
            p
        } else {
            project.root.join(p)
        }
    });
    let _ = PROJECT_STD.set(tree);
}

pub fn resolve() -> (StdSource, StdProvenance) {
    static RESOLVED: std::sync::OnceLock<(StdSource, StdProvenance)> = std::sync::OnceLock::new();
    RESOLVED.get_or_init(resolve_uncached).clone()
}

fn resolve_uncached() -> (StdSource, StdProvenance) {
    if let Some(p) = PROJECT_STD.get().and_then(Option::as_ref)
        && let Some(src) = classify(p)
    {
        return (src, StdProvenance::ProjectOverride);
    }
    if let Some(p) = vn_core::env::process().std.clone() {
        if p == STD_EMBEDDED_SENTINEL {
            return (StdSource::Embedded, StdProvenance::Env);
        }
        if let Some(src) = classify(Path::new(&p)) {
            return (src, StdProvenance::Env);
        }
    }
    if let Some(src) = dev_checkout_std() {
        return (src, StdProvenance::DevCheckout);
    }
    (StdSource::Embedded, StdProvenance::Embedded)
}

pub fn in_source_tree(file: &str) -> bool {
    static TREE_ROOT: std::sync::OnceLock<Option<(PathBuf, Option<PathBuf>)>> =
        std::sync::OnceLock::new();
    let Some((root, canon_root)) = TREE_ROOT.get_or_init(|| match resolve() {
        (StdSource::SourceTree(p), _) => {
            let canon = std::fs::canonicalize(&p).ok();
            Some((p, canon))
        }
        _ => None,
    }) else {
        return false;
    };

    let path = Path::new(file);
    match (std::fs::canonicalize(path).ok(), canon_root) {
        (Some(p), Some(r)) => p.starts_with(r),
        _ => path.starts_with(root),
    }
}

pub fn in_native_contracts(file: &str) -> bool {
    let (StdSource::SourceTree(std_dir), _) = resolve() else {
        return false;
    };
    let Some(crates) = std_dir.parent().map(|repo| repo.join("crates")) else {
        return false;
    };
    let (Ok(file), Ok(crates)) = (std::fs::canonicalize(file), std::fs::canonicalize(crates))
    else {
        return false;
    };
    let Ok(inside) = file.strip_prefix(crates) else {
        return false;
    };
    let mut parts = inside
        .components()
        .map(|part| part.as_os_str().to_string_lossy());
    parts
        .next()
        .is_some_and(|name| name.starts_with("vn-native-"))
        && parts.next().as_deref() == Some("src")
        && parts.next().as_deref() == Some("modules")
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
