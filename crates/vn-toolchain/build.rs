#![allow(clippy::disallowed_methods)]
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const FRONTEND_ROOTS: &[&str] = &["vn-pipeline", "vn-builtins"];
const RUNTIME_ROOTS: &[&str] = &[
    "vn-pipeline",
    "vn-builtins",
    "vn-aot-min",
    "vn-aot-net",
    "vn-aot-full",
];
const CONTRACT_EXTENSION: &str = "vn";
const SOURCE_EXTENSION: &str = "rs";

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let crates = manifest_dir.parent().expect("lives under crates/");
    let workspace = crates.parent().expect("crates/ lives under the workspace");

    let contracts = contract_files(crates);
    let frontend = identity(workspace, crates, FRONTEND_ROOTS, &contracts);
    let runtime = identity(workspace, crates, RUNTIME_ROOTS, &contracts);

    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("identities.rs");
    let std_tree = workspace.join("std");
    let text = format!(
        "pub const FRONTEND: u64 = {frontend:#018x};\n\
         pub const RUNTIME: u64 = {runtime:#018x};\n\
         pub const SOURCE_STD: &str = {:?};\n",
        std_tree.to_string_lossy()
    );
    std::fs::write(out, text).expect("cannot write identities.rs");
}

fn identity(workspace: &Path, crates: &Path, roots: &[&str], contracts: &[PathBuf]) -> u64 {
    let mut files = BTreeSet::new();
    for name in closure(crates, roots) {
        let dir = crates.join(&name);
        println!("cargo:rerun-if-changed={}", dir.join("src").display());
        println!(
            "cargo:rerun-if-changed={}",
            dir.join("Cargo.toml").display()
        );
        collect(&dir.join("src"), SOURCE_EXTENSION, &mut files);
        files.insert(dir.join("Cargo.toml"));
        let script = dir.join("build.rs");
        if script.is_file() {
            println!("cargo:rerun-if-changed={}", script.display());
            files.insert(script);
        }
    }
    files.extend(contracts.iter().cloned());
    let lockfile = workspace.join("Cargo.lock");
    println!("cargo:rerun-if-changed={}", lockfile.display());
    files.insert(lockfile);

    let mut stamp = Vec::new();
    for file in files {
        let relative = file.strip_prefix(workspace).unwrap_or(&file);
        stamp.extend_from_slice(relative.to_string_lossy().replace('\\', "/").as_bytes());
        let bytes =
            std::fs::read(&file).unwrap_or_else(|e| panic!("cannot read {}: {e}", file.display()));
        stamp.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        stamp.extend_from_slice(&bytes);
    }
    vn_core::fingerprint::fingerprint(&stamp)
}

fn closure(crates: &Path, roots: &[&str]) -> BTreeSet<String> {
    let mut reached: BTreeSet<String> = BTreeSet::new();
    let mut pending: Vec<String> = roots.iter().map(ToString::to_string).collect();
    while let Some(name) = pending.pop() {
        if !reached.insert(name.clone()) {
            continue;
        }
        let manifest = crates.join(&name).join("Cargo.toml");
        let text = std::fs::read_to_string(&manifest)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", manifest.display()));
        let table: toml::Table = text
            .parse()
            .unwrap_or_else(|e| panic!("cannot parse {}: {e}", manifest.display()));
        pending.extend(
            dependency_names(&table)
                .into_iter()
                .filter(|dependency| crates.join(dependency).join("Cargo.toml").is_file()),
        );
    }
    reached
}

fn dependency_names(manifest: &toml::Table) -> Vec<String> {
    let mut sections = vec![manifest];
    if let Some(targets) = manifest.get("target").and_then(toml::Value::as_table) {
        sections.extend(targets.values().filter_map(toml::Value::as_table));
    }
    sections
        .into_iter()
        .filter_map(|section| section.get("dependencies").and_then(toml::Value::as_table))
        .flat_map(|dependencies| dependencies.keys().cloned())
        .collect()
}

fn contract_files(crates: &Path) -> Vec<PathBuf> {
    let mut files = BTreeSet::new();
    let entries = std::fs::read_dir(crates).expect("cannot list crates/");
    for entry in entries.flatten() {
        let src = entry.path().join("src");
        let before = files.len();
        collect(&src, CONTRACT_EXTENSION, &mut files);
        if files.len() != before {
            println!("cargo:rerun-if-changed={}", src.display());
        }
    }
    files.into_iter().collect()
}

fn collect(dir: &Path, extension: &str, out: &mut BTreeSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, extension, out);
        } else if path.extension().is_some_and(|e| e == extension) {
            out.insert(path);
        }
    }
}
