use crate::cli::RemoveArgs;
use crate::error::CliError;
use crate::pm::{installer, lockfile};
use vn_core::term::terminal;
use vn_modules::project::Project;

pub fn execute(project: &Project, args: RemoveArgs) -> Result<(), CliError> {
    let manifest_path = super::pkg::manifest_path(project)?;
    let project_root = project.root.as_path();

    let mut manifest = project.manifest.clone();

    if !manifest.dependencies.contains_key(&args.alias) {
        return Err(CliError::fatal(format!(
            "dependency '{}' not found in vn.toml",
            args.alias
        )));
    }

    manifest.dependencies.remove(&args.alias);
    let before = lockfile::PmLockfile::load(&lockfile::lock_path(project_root)).ok();

    let local_pkg = crate::pm::cache::local_package_path(&project_root, &args.alias);
    if local_pkg.exists() {
        std::fs::remove_dir_all(&local_pkg)
            .map_err(|e| CliError::fatal(format!("cannot remove package dir: {e}")))?;
    }

    let lock_path = lockfile::lock_path(&project_root);
    let deps = crate::pm::parse_dependencies(&manifest.dependencies).map_err(CliError::fatal)?;

    if deps.is_empty() {
        super::pkg::revoke_replaced(&mut manifest, before.as_ref(), &[]);
        if lock_path.exists() {
            std::fs::remove_file(&lock_path)
                .map_err(|e| CliError::fatal(format!("cannot remove lockfile: {e}")))?;
        }
    } else {
        let existing = if lock_path.exists() {
            lockfile::PmLockfile::load(&lock_path).ok()
        } else {
            None
        };
        let result = installer::resolve_and_install(&project_root, &deps, existing.as_ref(), false)
            .map_err(CliError::fatal)?;
        super::pkg::revoke_replaced(&mut manifest, before.as_ref(), &result.lock.packages);
        result.lock.save(&lock_path).map_err(CliError::fatal)?;
    }
    manifest.permissions.remove(&args.alias);
    manifest.save(manifest_path)?;

    terminal::log(format!("Removed '{}'", args.alias));
    Ok(())
}
