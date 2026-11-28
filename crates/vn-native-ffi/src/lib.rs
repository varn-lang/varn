use vn_types::NativeGroup;

#[path = "modules/runtime/ffi/ffi.rs"]
pub mod ffi;

pub static GROUP: NativeGroup = NativeGroup {
    name: "ffi",
    entries: &[ffi::NATIVE_ENTRIES],
};
