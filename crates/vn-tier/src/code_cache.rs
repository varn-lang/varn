use std::sync::OnceLock;

use vn_core::env::JitCacheMode;
use vn_jit_image::timeline::{self, Stage};
use vn_types::mir::CompileKind;
use vn_types::{FunctionProto, VmValue};
use vn_vm::Tiered;

use crate::background::{self, Job, Persist};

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

fn image_key(bytes: &[u8], helpers: &vn_jit_image::JitHelpers, kind: CompileKind) -> u64 {
    let mut keyed = bytes.to_vec();
    keyed.extend_from_slice(&helpers.layout_hash().to_le_bytes());
    vn_jit_image::image_key(&keyed, kind)
}

pub fn compile(
    proto: &FunctionProto,
    constants: &[VmValue],
    helpers: vn_jit_image::JitHelpers,
    epochs: &dyn vn_jit_image::EpochSource,
    kind: CompileKind,
    pending: Option<&dyn vn_types::PendingCompile>,
) -> Tiered {
    let install = |image: &vn_jit_image::CodeImage| {
        vn_jit_image::install(image, proto, constants, helpers, epochs)
            .map_or(Tiered::Failed, Tiered::Ready)
    };
    if let Some(job) = pending {
        return match background::collect(job) {
            Some(Ok(image)) => install(&image),
            Some(Err(_)) | None => Tiered::Failed,
        };
    }
    let store = match (STORE.get(), jit_cache_mode()) {
        (Some(store), JitCacheMode::On | JitCacheMode::Verify) => Some(*store),
        (None, _) | (_, JitCacheMode::Off) => None,
    };
    let inline = !vn_jit_image::config().background || matches!(kind, CompileKind::Resume(_));
    let bytes = (store.is_some() || !inline)
        .then(|| {
            let _timed = timeline::span(Stage::Serialize);
            postcard::to_allocvec(proto).ok()
        })
        .flatten();
    let persist = store.zip(bytes.as_deref()).map(|(store, bytes)| Persist {
        store,
        generation: {
            let _timed = timeline::span(Stage::Identity);
            vn_jit::isa_identity()
        },
        key: image_key(bytes, &helpers, kind),
    });
    if let Some(persist) = &persist {
        let cached = {
            let _timed = timeline::span(Stage::CacheLoad);
            persist
                .store
                .load(persist.generation, persist.key)
                .and_then(|bytes| postcard::from_bytes::<vn_jit_image::CodeImage>(&bytes).ok())
        };
        if let Some(image) = cached {
            if jit_cache_mode() == JitCacheMode::Verify {
                verify(proto, constants, helpers, kind, &image);
            }
            if let Tiered::Ready(compiled) = install(&image) {
                return Tiered::Ready(compiled);
            }
        }
    }
    if !inline && let Some(proto_bytes) = bytes {
        let job = Job {
            label: timeline::label_of(proto.name.as_deref(), kind),
            proto: proto_bytes,
            constants: constants.to_vec(),
            helpers,
            kind,
            persist,
        };
        return background::submit(job).map_or(Tiered::Failed, Tiered::Pending);
    }
    let Ok(image) = vn_jit::lower(proto, constants, helpers, kind) else {
        return Tiered::Failed;
    };
    if let Some(persist) = persist {
        persist.save(&image, timeline::label_of(proto.name.as_deref(), kind));
    }
    install(&image)
}

fn verify(
    proto: &FunctionProto,
    constants: &[VmValue],
    helpers: vn_jit_image::JitHelpers,
    kind: CompileKind,
    cached: &vn_jit_image::CodeImage,
) {
    let fresh = vn_jit::lower(proto, constants, helpers, kind)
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
