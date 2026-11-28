use vn_types::NativeGroup;

#[path = "modules/runtime/compress/compress.rs"]
pub mod compress;

pub static GROUP: NativeGroup = NativeGroup {
    name: "compress",
    entries: &[compress::NATIVE_ENTRIES],
};
