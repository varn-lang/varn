use vn_types::NativeGroup;

#[path = "modules/runtime/gpu/gpu.rs"]
pub mod gpu;

pub static GROUP: NativeGroup = NativeGroup {
    name: "gpu",
    entries: &[gpu::NATIVE_ENTRIES],
};
