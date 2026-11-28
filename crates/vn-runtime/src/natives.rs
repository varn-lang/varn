use std::sync::OnceLock;
use vn_native_core::{Registry, RegistryNatives};

pub fn registry() -> &'static Registry {
    static FULL: OnceLock<Registry> = OnceLock::new();
    FULL.get_or_init(|| {
        Registry::new()
            .with(&vn_native_core::modules::CORE)
            .with(&vn_native_core::modules::LIGHT)
            .with(&vn_native_net::GROUP)
            .with(&vn_native_sqlite::GROUP)
            .with(&vn_native_compress::GROUP)
            .with(&vn_native_ui::GROUP)
            .with(&vn_native_gpu::GROUP)
            .with(&vn_native_ffi::GROUP)
    })
}

pub static NATIVES: RegistryNatives = RegistryNatives::new(registry);

pub fn unlinked_modules(required: &[String]) -> Vec<&str> {
    let linked = registry();
    required
        .iter()
        .map(String::as_str)
        .filter(|module| !linked.has_module(module))
        .collect()
}

pub fn require_linked(required: &[String]) -> Result<(), String> {
    let missing = unlinked_modules(required);
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "native modules not linked into this runtime: {}",
        missing.join(", ")
    ))
}
