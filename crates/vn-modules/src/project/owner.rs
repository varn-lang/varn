use std::path::PathBuf;

use crate::project::names::{ENV_DIR_NAME, MODULES_DIR_NAME};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageOwner {
    pub project_root: PathBuf,
    pub name: String,
}

pub fn package_owner(module_path: &str) -> Option<PackageOwner> {
    let parts: Vec<&str> = module_path.split(['/', '\\']).collect();
    let at = parts
        .windows(2)
        .position(|pair| pair == [ENV_DIR_NAME, MODULES_DIR_NAME])?;
    let rest = &parts[at + 2..];
    let first = rest.first()?;
    let name = if first.starts_with('@') {
        format!("{first}/{}", rest.get(1)?)
    } else {
        (*first).to_string()
    };
    Some(PackageOwner {
        project_root: PathBuf::from(parts[..at].join("/")),
        name,
    })
}
