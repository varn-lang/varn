use super::ids::{DEFAULT_PACKAGE_VERSION, PKG_PREFIX, RELATIVE_EXPORT_PREFIX};
use crate::project::{Anchor, Manifest, Project, ENV_DIR_NAME, MANIFEST_FILE, MODULES_DIR_NAME};
use semver::{Version, VersionReq};
use std::path::{Path, PathBuf};

pub fn is_pkg_specifier(specifier: &str) -> bool {
    specifier.starts_with(PKG_PREFIX)
        || (!specifier.starts_with('.')
            && !specifier.starts_with('/')
            && !specifier.starts_with('\\')
            && !specifier.contains(':'))
}

pub fn split_pkg_specifier(specifier: &str) -> Option<(String, Option<String>)> {
    let raw = specifier.strip_prefix(PKG_PREFIX).unwrap_or(specifier);
    if raw.is_empty() {
        return None;
    }

    if let Some(rest) = raw.strip_prefix('@') {
        let mut parts = rest.splitn(3, '/');
        let scope = parts.next()?;
        let name = parts.next()?;
        if scope.is_empty() || name.is_empty() {
            return None;
        }
        let package = format!("@{scope}/{name}");
        let subpath = parts
            .next()
            .map(|s| s.trim_matches('/').to_owned())
            .filter(|s| !s.is_empty());
        return Some((package, subpath));
    }

    let mut parts = raw.splitn(2, '/');
    let package = parts.next()?.trim();
    if package.is_empty() {
        return None;
    }
    let subpath = parts
        .next()
        .map(|s| s.trim_matches('/').to_owned())
        .filter(|s| !s.is_empty());
    Some((package.to_owned(), subpath))
}

pub fn resolve_pkg_specifier(base_dir: &Path, specifier: &str) -> Result<String, String> {
    resolve_pkg_specifier_detailed(base_dir, specifier).map(|r| r.resolved_path)
}

#[derive(Clone, Debug)]
pub struct PackageResolution {
    pub specifier: String,
    pub package: String,
    pub version: String,
    pub subpath: String,
    pub package_root: String,
    pub resolved_path: String,
}

pub fn resolve_pkg_specifier_detailed(
    base_dir: &Path,
    specifier: &str,
) -> Result<PackageResolution, String> {
    let (package_name, subpath) = split_pkg_specifier(specifier)
        .ok_or_else(|| format!("invalid package specifier '{specifier}'"))?;
    let package_root = find_package_root(base_dir, &package_name)?.ok_or_else(|| {
        format!(
            "package '{package_name}' not found from {}",
            base_dir.display()
        )
    })?;

    let manifest = load_package_manifest(&package_root)?;
    let version = manifest
        .version
        .clone()
        .unwrap_or_else(|| DEFAULT_PACKAGE_VERSION.to_owned());
    enforce_dependency_constraint(base_dir, &package_name, &version)?;
    let sub = subpath.unwrap_or_default();

    let entry = resolve_export_target(&package_root, &manifest, &package_name, &sub)?;
    let resolved = resolve_path_candidates(&entry).ok_or_else(|| {
        format!(
            "export target not found for '{specifier}': {}",
            entry.display()
        )
    })?;
    let root = canonical_or_original(&package_root);
    if !Path::new(&resolved).starts_with(Path::new(&root)) {
        return Err(format!(
            "'{specifier}' resolves to {resolved}, outside its package at {root}"
        ));
    }

    Ok(PackageResolution {
        specifier: specifier.to_owned(),
        package: package_name,
        version,
        subpath: sub,
        package_root: root,
        resolved_path: resolved,
    })
}

pub fn public_entries(package_root: &Path) -> Result<Vec<String>, String> {
    let manifest = load_package_manifest(package_root)?;
    let root = canonical_or_original(package_root);
    let mut targets: Vec<PathBuf> = resolve_export_target(package_root, &manifest, &root, "")
        .ok()
        .into_iter()
        .collect();
    for target in manifest.exports.values() {
        let relative = target.trim_start_matches(RELATIVE_EXPORT_PREFIX);
        match relative.split_once('*') {
            Some((prefix, suffix)) => {
                for file in source_files(package_root)? {
                    let name = vn_core::paths::portable_path(&file.to_string_lossy());
                    let inside = name
                        .strip_prefix(&vn_core::paths::portable_path(
                            &package_root.to_string_lossy(),
                        ))
                        .unwrap_or(&name)
                        .trim_start_matches('/');
                    if inside.starts_with(prefix) && inside.ends_with(suffix) {
                        targets.push(file);
                    }
                }
            }
            None => targets.push(package_root.join(relative)),
        }
    }
    Ok(targets
        .iter()
        .filter_map(|target| canonical_or_string(target))
        .filter(|path| Path::new(path).starts_with(Path::new(&root)))
        .collect())
}

fn source_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries =
            std::fs::read_dir(&dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() {
                if path.file_name().is_none_or(|name| name != ENV_DIR_NAME) {
                    pending.push(path);
                }
            } else if path
                .extension()
                .is_some_and(|ext| ext == vn_core::file_ext::SOURCE)
            {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn resolve_export_target(
    package_root: &Path,
    manifest: &Manifest,
    package_name: &str,
    sub: &str,
) -> Result<PathBuf, String> {
    let export_key = if sub.is_empty() {
        ".".to_owned()
    } else {
        format!("./{sub}")
    };

    if let Some(target) = manifest.exports.get(&export_key) {
        let entry = package_root.join(target.trim_start_matches(RELATIVE_EXPORT_PREFIX));
        if entry.exists() {
            return Ok(entry);
        }
    }

    let mut wildcard_keys: Vec<&String> = manifest
        .exports
        .keys()
        .filter(|k| k.contains('*'))
        .collect();
    wildcard_keys.sort();
    for key in wildcard_keys {
        let val = &manifest.exports[key];
        let prefix = key.trim_end_matches('*');
        if let Some(matched_suffix) = export_key.strip_prefix(prefix) {
            let resolved_val = val.replace('*', matched_suffix);
            let entry = package_root.join(resolved_val.trim_start_matches(RELATIVE_EXPORT_PREFIX));
            if entry.exists() {
                return Ok(entry);
            }
        }
    }

    if sub.is_empty() {
        if let Some(ref main_field) = manifest.main {
            let main_path =
                package_root.join(main_field.trim_start_matches(RELATIVE_EXPORT_PREFIX));
            if main_path.exists() {
                return Ok(main_path);
            }
        }
        for candidate_name in &["index.vn", "main.vn", "src/index.vn", "src/main.vn"] {
            let cand = package_root.join(candidate_name);
            if cand.exists() {
                return Ok(cand);
            }
        }
    } else {
        let sub_with_ext = if sub.ends_with(vn_core::file_ext::SOURCE_SUFFIX) {
            sub.to_owned()
        } else {
            format!("{sub}{}", vn_core::file_ext::SOURCE_SUFFIX)
        };
        for candidate_rel in &[
            sub,
            &sub_with_ext,
            &format!("src/{sub_with_ext}"),
            &format!("{sub}/index.vn"),
        ] {
            let cand = package_root.join(candidate_rel);
            if cand.exists() {
                return Ok(cand);
            }
        }
    }

    Err(format!(
        "cannot resolve subpath '{sub}' in package '{}' (root: {})",
        manifest.name.as_deref().unwrap_or(package_name),
        package_root.display()
    ))
}

fn find_package_root(base_dir: &Path, package_name: &str) -> Result<Option<PathBuf>, String> {
    for dir in base_dir.ancestors() {
        let env_modules = dir
            .join(ENV_DIR_NAME)
            .join(MODULES_DIR_NAME)
            .join(package_name);
        if env_modules.exists() {
            return Ok(Some(env_modules));
        }

        let manifest = Manifest::load_in(dir).map_err(|e| e.to_string())?;
        if manifest.is_some_and(|m| m.name.as_deref() == Some(package_name)) {
            return Ok(Some(dir.to_path_buf()));
        }
    }
    Ok(None)
}

fn load_package_manifest(package_root: &Path) -> Result<Manifest, String> {
    Manifest::load_in(package_root)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| {
            format!(
                "missing {} in package root {}",
                MANIFEST_FILE,
                package_root.display()
            )
        })
}

pub(crate) fn resolve_path_candidates(target: &Path) -> Option<String> {
    canonical_or_string(target)
}

fn canonical_or_string(path: &Path) -> Option<String> {
    if !path.exists() {
        return None;
    }
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return Some(vn_core::paths::portable_path(&canonical.to_string_lossy()));
    }
    Some(vn_core::paths::portable_path(&path.to_string_lossy()))
}

fn enforce_dependency_constraint(
    base_dir: &Path,
    package_name: &str,
    resolved_version: &str,
) -> Result<(), String> {
    let owner = Project::discover(Anchor::Dir(base_dir)).map_err(|e| e.to_string())?;
    let Some(required) = owner.manifest.dependencies.get(package_name) else {
        return Ok(());
    };

    let req_str = if let Some((_, semver_part)) = required.rsplit_once('@') {
        semver_part
    } else {
        required.as_str()
    };

    if required.starts_with("path:") || req_str == "*" {
        return Ok(());
    }

    let req = VersionReq::parse(req_str).map_err(|e| {
        format!(
            "invalid semver constraint '{}' for dependency '{}': {}",
            req_str, package_name, e
        )
    })?;
    let resolved = Version::parse(resolved_version).map_err(|e| {
        format!(
            "invalid resolved version '{}' for dependency '{}': {}",
            resolved_version, package_name, e
        )
    })?;
    if !req.matches(&resolved) {
        return Err(format!(
            "dependency constraint mismatch for '{}': requires '{}', resolved '{}'",
            package_name, req_str, resolved_version
        ));
    }
    Ok(())
}

pub fn canonical_or_original(path: &Path) -> String {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return vn_core::paths::portable_path(&canonical.to_string_lossy());
    }
    vn_core::paths::portable_path(&path.to_string_lossy())
}
