use std::sync::OnceLock;
use vn_native_core::Registry;

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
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

fn main() {
    std::process::exit(vn_aot_rt::run(registry, &vn_aot_rt::APPENDED_TRAILER));
}
