use crate::error::CliError;
use crate::pm::{installer, lockfile};
use vn_core::term::terminal;
use vn_modules::project::Project;

pub fn execute(session: &vn_pipeline::Session, project: &Project) -> Result<(), CliError> {
    super::pkg::manifest_path(project)?;
    let project_root = project.root.as_path();

    let lock_path = lockfile::lock_path(&project_root);

    if lock_path.exists() {
        let lock = lockfile::PmLockfile::load(&lock_path).map_err(CliError::fatal)?;
        if lock.packages.is_empty() {
            terminal::log("Nothing to install.");
            return Ok(());
        }
        terminal::log(format!(
            "Installing {} package(s) from lockfile...",
            lock.packages.len()
        ));
        installer::install_locked(&project_root, &lock).map_err(CliError::fatal)?;
        super::pkg::report_permissions(session, project_root, &lock.packages);
    } else {
        let deps = crate::pm::parse_dependencies(&project.manifest.dependencies)
            .map_err(CliError::fatal)?;
        if deps.is_empty() {
            terminal::log("No dependencies declared in vn.toml.");
            return Ok(());
        }
        terminal::log(format!("Resolving {} dependency(ies)...", deps.len()));
        let result = installer::resolve_and_install(&project_root, &deps, None, false)
            .map_err(CliError::fatal)?;
        result.lock.save(&lock_path).map_err(CliError::fatal)?;
        terminal::log("Lockfile written.");
        super::pkg::report_permissions(session, project_root, &result.lock.packages);
    }

    terminal::log("Done.");
    Ok(())
}
