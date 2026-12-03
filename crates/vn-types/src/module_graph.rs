use std::collections::BTreeMap;

use crate::chunk::FunctionProto;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ImportResolution {
    pub from_dir: String,
    pub specifier: String,
    pub target: Option<String>,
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
pub struct CompiledProgram {
    pub entry_path: String,
    pub modules: BTreeMap<String, FunctionProto>,
    pub tests: Vec<TestEntry>,
    pub required_native_modules: Vec<String>,
    pub required_capabilities: Vec<String>,
}

impl CompiledProgram {
    pub fn entry_proto(&self) -> Option<&FunctionProto> {
        self.modules.get(&self.entry_path)
    }
}
