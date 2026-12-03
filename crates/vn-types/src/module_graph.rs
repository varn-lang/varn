use std::collections::BTreeMap;

use crate::chunk::FunctionProto;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PackageNode {
    pub specifier: String,
    pub package: String,
    pub version: String,
    pub subpath: String,
    pub resolved_path: String,
    pub integrity: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct TestEntry {
    pub name: String,
    pub is_async: bool,
    pub global: u32,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ModuleDiagnostics {
    pub path: String,
    pub diagnostics: Vec<vn_core::Diagnostic>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ModuleGraphArtifact {
    pub entry_path: String,
    pub graph_hash: u64,
    pub source_hashes: BTreeMap<String, u64>,
    pub modules: BTreeMap<String, FunctionProto>,
    #[serde(default)]
    pub package_nodes: Vec<PackageNode>,
    #[serde(default)]
    pub tests: Vec<TestEntry>,
    #[serde(default)]
    pub required_native_modules: Vec<String>,
    #[serde(default)]
    pub required_capabilities: Vec<String>,
    pub warnings: Vec<ModuleDiagnostics>,
}

impl ModuleGraphArtifact {
    pub fn entry_proto(&self) -> Option<&FunctionProto> {
        self.modules.get(&self.entry_path)
    }
}
