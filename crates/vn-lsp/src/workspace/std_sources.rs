use std::path::PathBuf;

use vn_modules::library::Library;

const DIR_NAME: &str = "std-src";

pub fn root(library: &Library) -> PathBuf {
    vn_core::paths::vn_home_dir()
        .join(DIR_NAME)
        .join(format!("{:016x}", library.image_identity()))
}

fn path_for_specifier(library: &Library, specifier: &str) -> Option<PathBuf> {
    let (kind, name) = specifier.split_once(':')?;
    Some(root(library).join(kind).join(format!("{name}.vn")))
}

pub fn materialize(library: &Library) {
    for spec in library.specs() {
        let Some(source) = library.module(spec.id).map(|m| m.source) else {
            continue;
        };
        let Some(path) = path_for_specifier(library, spec.id) else {
            continue;
        };

        if std::fs::read_to_string(&path).is_ok_and(|existing| existing == source) {
            continue;
        }
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_err()
        {
            continue;
        }
        let _ = std::fs::write(&path, source);
    }
}

pub fn specifier_from_path(library: &Library, path: &str) -> Option<String> {
    let normalized = vn_core::paths::portable_path(path);

    if let Some(rest) = strip_root(&normalized, &root(library)) {
        let (kind, file) = rest.split_once('/')?;
        return Some(format!(
            "{kind}:{}",
            file.strip_suffix(vn_core::file_ext::SOURCE_SUFFIX)?
        ));
    }

    if let Some(tree) = library.tree_root()
        && let Some(rest) = strip_root(&normalized, tree)
        && !rest.contains('/')
    {
        return Some(format!(
            "{}{}",
            vn_core::ModuleKind::Stdlib.prefix(),
            rest.strip_suffix(vn_core::file_ext::SOURCE_SUFFIX)?
        ));
    }

    None
}

fn strip_root(normalized_path: &str, root: &std::path::Path) -> Option<String> {
    let root = vn_core::paths::portable_path(&root.to_string_lossy());
    Some(
        normalized_path
            .strip_prefix(&root)?
            .trim_start_matches('/')
            .to_owned(),
    )
}

pub fn is_mirrored_uri(library: &Library, uri: &str) -> bool {
    let path = vn_core::paths::portable_path(&vn_modules::resolver::uri_to_path(uri));
    let root = vn_core::paths::portable_path(&root(library).to_string_lossy());
    path.starts_with(&root)
}

pub fn resolve_module_file(library: &Library, specifier: &str) -> Option<PathBuf> {
    let path = library
        .source_path(specifier)
        .filter(|p| p.is_file())
        .or_else(|| path_for_specifier(library, specifier).filter(|p| p.is_file()))?;
    Some(std::fs::canonicalize(&path).unwrap_or(path))
}
