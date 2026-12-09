use crate::pm::{lockfile::LockPackage, DepOrigin, PmLockfile};
use crate::{cli::PkgCommands, error::CliError};
use std::path::Path;
use vn_core::term::terminal;
use vn_modules::project::{Manifest, Project};
use vn_pipeline::Session;

pub fn manifest_path(project: &Project) -> Result<&Path, CliError> {
    project
        .manifest_path
        .as_deref()
        .ok_or_else(|| CliError::fatal("no vn.toml found — run `vn init` first"))
}

pub fn execute(session: &Session, project: &Project, cmd: PkgCommands) -> Result<(), CliError> {
    match cmd {
        PkgCommands::Add(args) => super::add::execute(session, project, args),
        PkgCommands::Remove(args) => super::remove::execute(project, args),
        PkgCommands::Install => super::install::execute(session, project),
        PkgCommands::Update => super::update::execute(session, project),
        PkgCommands::Tree => execute_tree(project),
        PkgCommands::Verify => execute_verify(project),
    }
}

pub fn report_permissions(session: &Session, project_root: &Path, packages: &[LockPackage]) {
    for pkg in packages {
        let authority = match session.package_authority(project_root, &pkg.name) {
            Ok(authority) => authority,
            Err(error) => {
                terminal::info(format!("cannot tell what '{}' needs: {error}", pkg.name));
                continue;
            }
        };
        if authority.missing.is_empty() {
            continue;
        }
        terminal::log(format!(
            "\n'{}' needs permissions that you have not given it:",
            authority.package
        ));
        for reason in &authority.missing {
            terminal::log(format!(
                "  {:<11} {} ({}:{})",
                reason.capability, reason.what, reason.file, reason.line
            ));
        }
        let permissions: Vec<String> = authority
            .permissions
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect();
        terminal::log(format!(
            "Without them it does not compile. If you trust it, write in vn.toml:\n\n  [permissions]\n  {} = [{}]",
            quoted_key(&authority.package),
            permissions.join(", ")
        ));
    }
}

fn quoted_key(name: &str) -> String {
    if name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        name.to_string()
    } else {
        format!("\"{name}\"")
    }
}

pub fn revoke_replaced(
    manifest: &mut Manifest,
    before: Option<&PmLockfile>,
    after: &[LockPackage],
) -> Vec<String> {
    let Some(before) = before else {
        return Vec::new();
    };
    let source = |origin: &str| DepOrigin::parse(origin).ok();
    let replaced: Vec<String> = before
        .packages
        .iter()
        .filter(|old| {
            !after.iter().any(|new| {
                new.name == old.name
                    && matches!(
                        (source(&old.origin), source(&new.origin)),
                        (Some(old), Some(new)) if old.same_source(&new)
                    )
            })
        })
        .map(|old| old.name.clone())
        .filter(|name| manifest.permissions.remove(name).is_some())
        .collect();
    for name in &replaced {
        terminal::log(format!(
            "Removed the permissions of '{name}': that name no longer points to the same package."
        ));
    }
    replaced
}

fn execute_tree(project: &Project) -> Result<(), CliError> {
    manifest_path(project)?;
    let project_root = project.root.as_path();
    let manifest = &project.manifest;
    let project_name = manifest.name.as_deref().unwrap_or("project");
    let version = manifest.version.as_deref().unwrap_or("0.0.0");

    terminal::log(format!(
        "{project_name}@{version} ({})",
        project_root.display()
    ));

    let lock_path = crate::pm::lockfile::lock_path(project_root);
    if lock_path.exists()
        && let Ok(lock) = crate::pm::PmLockfile::load(&lock_path)
    {
        let total = lock.packages.len();
        for (idx, pkg) in lock.packages.iter().enumerate() {
            let is_last = idx + 1 == total;
            let branch = if is_last { "└── " } else { "├── " };
            terminal::log(format!(
                "{branch}{}@{} ({})",
                pkg.name, pkg.version, pkg.origin
            ));
        }
        return Ok(());
    }

    let deps = crate::pm::parse_dependencies(&manifest.dependencies).map_err(CliError::fatal)?;
    let total = deps.len();
    for (idx, (alias, origin)) in deps.iter().enumerate() {
        let is_last = idx + 1 == total;
        let branch = if is_last { "└── " } else { "├── " };
        terminal::log(format!("{branch}{alias} → {}", origin.to_origin_string()));
    }

    Ok(())
}

fn execute_verify(project: &Project) -> Result<(), CliError> {
    manifest_path(project)?;
    let project_root = project.root.as_path();

    terminal::log("Auditing project package integrity...");

    let lock_path = crate::pm::lockfile::lock_path(project_root);
    if !lock_path.exists() {
        terminal::info("No vn.lock found. Run `vn pkg install` to generate lockfile.");
        return Ok(());
    }

    let lock = crate::pm::PmLockfile::load(&lock_path).map_err(CliError::fatal)?;
    let issues = lock.verify_project_integrity(project_root);

    if issues.is_empty() {
        terminal::log("✔ All packages and lockfile checksums are intact!");
    } else {
        terminal::log(format!("⚠ Found {} issue(s):", issues.len()));
        for issue in issues {
            terminal::info(format!("  - {issue}"));
        }
    }

    Ok(())
}
