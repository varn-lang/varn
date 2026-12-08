use std::path::{Path, PathBuf};

pub const STD_SEALED_SENTINEL: &str = "@sealed";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StdSource {
    SourceTree(PathBuf),

    Sealed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdProvenance {
    Flag,
    Env,
    Manifest,
    Sealed,
    BuildTree,
}

pub struct StdRequest<'a> {
    pub flag: Option<&'a str>,
    pub env: Option<&'a str>,
    pub manifest: Option<PathBuf>,
}

impl StdRequest<'_> {
    pub fn resolve(self) -> Result<(StdSource, StdProvenance), String> {
        let written = [
            (self.flag, StdProvenance::Flag),
            (self.env, StdProvenance::Env),
        ]
        .into_iter()
        .find_map(|(value, provenance)| value.map(|value| (value, provenance)));
        let (source, provenance) = match (written, self.manifest) {
            (Some((value, provenance)), _) if value == STD_SEALED_SENTINEL => {
                return Ok((StdSource::Sealed, provenance))
            }
            (Some((value, provenance)), _) => (PathBuf::from(value), provenance),
            (None, Some(tree)) => (tree, StdProvenance::Manifest),
            (None, None) => return Ok((StdSource::Sealed, StdProvenance::Sealed)),
        };
        if source.is_dir() {
            Ok((StdSource::SourceTree(source), provenance))
        } else {
            Err(format!(
                "the standard library at '{}' is not a directory",
                source.display()
            ))
        }
    }
}

pub fn manifest_tree(project: &crate::project::Project) -> Option<PathBuf> {
    project.manifest.std.as_ref().map(|rel| {
        let path = PathBuf::from(rel);
        if path.is_absolute() {
            path
        } else {
            project.root.join(path)
        }
    })
}

pub struct TreeModule {
    pub id: String,
    pub path: String,
    pub len: u64,
    pub modified: std::time::SystemTime,
}

pub struct SourceModule {
    pub id: String,
    pub path: String,
    pub source: String,
}

pub fn read_modules(root: &Path, modules: &[TreeModule]) -> std::io::Result<Vec<SourceModule>> {
    let read = |module: &TreeModule| {
        let file = root.join(&module.path);
        let source = std::fs::read_to_string(&file).map_err(|e| {
            std::io::Error::new(e.kind(), format!("cannot read {}: {e}", file.display()))
        })?;
        Ok(SourceModule {
            id: module.id.clone(),
            path: module.path.clone(),
            source,
        })
    };
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let share = modules.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = modules
            .chunks(share)
            .map(|chunk| {
                scope.spawn(move || chunk.iter().map(read).collect::<std::io::Result<Vec<_>>>())
            })
            .collect();
        let mut all = Vec::with_capacity(modules.len());
        for handle in handles {
            match handle.join() {
                Ok(part) => all.extend(part?),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        Ok(all)
    })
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
                modified: meta
                    .modified()
                    .unwrap_or_else(|_| std::time::SystemTime::now()),
            });
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}
