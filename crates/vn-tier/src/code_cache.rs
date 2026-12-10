use std::sync::OnceLock;

use vn_core::env::JitCacheMode;
use vn_types::{FunctionProto, VmValue};

pub trait CodeStore: Send + Sync {
    fn load(&self, generation: u64, key: u64) -> Option<Vec<u8>>;
    fn store(&self, generation: u64, key: u64, bytes: &[u8]);
}

static STORE: OnceLock<&'static dyn CodeStore> = OnceLock::new();

pub fn register_code_store(store: &'static dyn CodeStore) {
    let _ = STORE.set(store);
}

static MODE: OnceLock<JitCacheMode> = OnceLock::new();

pub fn configure(mode: JitCacheMode) -> bool {
    MODE.set(mode).is_ok()
}

pub fn jit_cache_mode() -> JitCacheMode {
    *MODE.get_or_init(JitCacheMode::default)
}

fn key(
    proto: &FunctionProto,
    helpers: &vn_jit_image::JitHelpers,
    osr: Option<vn_types::ssa::OsrRequest>,
) -> Option<u64> {
    let mut bytes = postcard::to_allocvec(proto).ok()?;
    bytes.extend_from_slice(&helpers.layout_hash().to_le_bytes());
    if let Some(req) = osr {
        bytes.extend_from_slice(&(req.ip as u64).to_le_bytes());
    }
    Some(vn_core::fingerprint::fingerprint(&bytes))
}

pub fn compile(
    proto: &FunctionProto,
    constants: &[VmValue],
    helpers: vn_jit_image::JitHelpers,
    epochs: &dyn vn_jit_image::EpochSource,
    osr: Option<vn_types::ssa::OsrRequest>,
) -> Result<vn_jit_image::Compiled, String> {
    let store = match (STORE.get(), jit_cache_mode()) {
        (Some(store), JitCacheMode::On | JitCacheMode::Verify) => *store,
        (None, _) | (_, JitCacheMode::Off) => {
            return vn_jit::compile(proto, constants, helpers, epochs, osr)
        }
    };
    let generation = vn_jit::isa_identity();
    let key = key(proto, &helpers, osr);
    let cached = key
        .and_then(|k| store.load(generation, k))
        .and_then(|bytes| postcard::from_bytes::<vn_jit_image::CodeImage>(&bytes).ok());
    if let Some(image) = cached {
        if jit_cache_mode() == JitCacheMode::Verify {
            verify(proto, constants, helpers, osr, &image);
        }
        if let Ok(compiled) = vn_jit_image::install(&image, proto, constants, helpers, epochs) {
            return Ok(compiled);
        }
    }
    let image = vn_jit::lower(proto, constants, helpers, osr)?;
    if let Some(k) = key
        && image.persistable()
        && let Ok(bytes) = postcard::to_allocvec(&image)
    {
        store.store(generation, k, &bytes);
    }
    vn_jit_image::install(&image, proto, constants, helpers, epochs)
}

fn verify(
    proto: &FunctionProto,
    constants: &[VmValue],
    helpers: vn_jit_image::JitHelpers,
    osr: Option<vn_types::ssa::OsrRequest>,
    cached: &vn_jit_image::CodeImage,
) {
    let fresh = vn_jit::lower(proto, constants, helpers, osr)
        .ok()
        .and_then(|image| postcard::to_allocvec(&image).ok());
    let cached = postcard::to_allocvec(cached).ok();
    if fresh != cached {
        eprintln!(
            "VN_JIT_CACHE verify: cached code differs from a fresh compile of {}",
            proto.name.as_deref().unwrap_or("<module>")
        );
        std::process::exit(70);
    }
}
