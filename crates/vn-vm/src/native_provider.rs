use std::sync::OnceLock;
use vn_types::native_provider::NativeProvider;

static PROVIDER: OnceLock<&'static dyn NativeProvider> = OnceLock::new();

pub fn install_native_provider(provider: &'static dyn NativeProvider) {
    let installed = PROVIDER.get_or_init(|| provider);
    assert!(
        std::ptr::addr_eq(
            *installed as *const dyn NativeProvider,
            provider as *const dyn NativeProvider
        ),
        "vn-vm ya tiene otro NativeProvider instalado"
    );
}

pub(crate) fn natives() -> &'static dyn NativeProvider {
    *PROVIDER.get().expect(
        "vn-vm sin NativeProvider: la raiz de composicion debe llamar a install_native_provider",
    )
}
