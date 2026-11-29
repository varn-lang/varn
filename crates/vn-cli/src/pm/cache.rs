use std::path::PathBuf;

use crate::pm::origin::DepOrigin;

pub fn global_cache_root() -> PathBuf {
    vn_core::paths::vn_cache_dir()
}

pub fn cached_package_path(origin: &DepOrigin, version: &str) -> PathBuf {
    match origin {
        DepOrigin::Remote {
            host, user, repo, ..
        } => global_cache_root()
            .join(host.replace('.', "_"))
            .join(user)
            .join(repo)
            .join(version),
        DepOrigin::LocalPath { path } => path.clone(),
    }
}

pub fn local_package_path(project_root: &std::path::Path, alias: &str) -> PathBuf {
    project_root
        .join(vn_modules::project::ENV_DIR_NAME)
        .join(vn_modules::project::MODULES_DIR_NAME)
        .join(alias)
}

pub fn is_cached(origin: &DepOrigin, version: &str, expected_integrity: &str) -> bool {
    match origin {
        DepOrigin::LocalPath { path } => path.exists(),
        DepOrigin::Remote { .. } => {
            let path = cached_package_path(origin, version);
            crate::pm::fetcher::verify_cached(&path, expected_integrity)
        }
    }
}
