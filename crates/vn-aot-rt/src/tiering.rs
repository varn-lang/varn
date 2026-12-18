use rustc_hash::FxHashMap;
use vn_jit_image::{image_key, CodeImage, Compiled, EpochSource, JitHelpers};
use vn_types::{FunctionProto, VmValue};
use vn_vm::Tiering;

pub struct ImageTiering {
    images: FxHashMap<u64, CodeImage>,
}

impl ImageTiering {
    pub fn new(images: FxHashMap<u64, CodeImage>) -> Self {
        Self { images }
    }
}

impl Tiering for ImageTiering {
    fn tiers(&self) -> bool {
        true
    }

    fn eager(&self) -> bool {
        true
    }

    fn compile(
        &self,
        proto: &FunctionProto,
        constants: &[VmValue],
        helpers: JitHelpers,
        epochs: &dyn EpochSource,
        kind: vn_types::ssa::CompileKind,
    ) -> Result<Compiled, String> {
        let bytes = postcard::to_allocvec(proto).map_err(|e| e.to_string())?;
        let key = image_key(&bytes, kind);
        let image = self.images.get(&key).ok_or_else(|| {
            let message = format!(
                "no AOT image for {} ({})",
                proto.name.as_deref().unwrap_or("<module>"),
                proto.chunk.source_file
            );
            eprintln!("aot: {message}");
            message
        })?;
        vn_jit_image::install(image, proto, constants, helpers, epochs)
    }
}
