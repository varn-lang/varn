use crate::error::CliError;
use crate::pm::{installer, lockfile};
use vn_core::term::terminal;
use vn_modules::project::Project;

pub fn execute(session: &vn_pipeline::Session, project: &Project) -> Result<(), CliError> {
    let manifest_path = super::pkg::manifest_path(project)?;
    let project_root = project.root.as_path();

    let deps =
        crate::pm::parse_dependencies(&project.manifest.dependencies).map_err(CliError::fatal)?;

    if deps.is_empty() {
        terminal::log("No dependencies to update.");
        return Ok(());
    }

    terminal::log(format!("Updating {} dependency(ies)...", deps.len()));

    let result = installer::resolve_and_install(&project_root, &deps, None, true)
        .map_err(CliError::fatal)?;

    let lock_path = lockfile::lock_path(project_root);
    let before = lockfile::PmLockfile::load(&lock_path).ok();
    let mut manifest = project.manifest.clone();
    if !super::pkg::revoke_replaced(&mut manifest, before.as_ref(), &result.lock.packages)
        .is_empty()
    {
        manifest.save(manifest_path)?;
    }
    result.lock.save(&lock_path).map_err(CliError::fatal)?;

    for pkg in &result.lock.packages {
        terminal::log(format!("  {} → v{}", pkg.name, pkg.version));
    }
    terminal::log("Lockfile updated.");
    super::pkg::report_permissions(session, project_root, &result.lock.packages);
    Ok(())
}
