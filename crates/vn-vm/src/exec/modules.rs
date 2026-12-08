use crate::error::{RuntimeError, VmResult};
use vn_core::ModuleId;

pub fn resolve_specifier_from_path(specifier: &str, source_file: &str) -> VmResult<ModuleId> {
    let from = if source_file.is_empty() {
        ModuleId::local_str(".")
    } else {
        ModuleId::from_canonical_str(source_file)
    };
    vn_modules::resolver::resolve(specifier, &from).map_err(RuntimeError::new)
}
