use vn_types::NativeGroup;

#[path = "modules/runtime/net/net.rs"]
pub mod net;

pub static GROUP: NativeGroup = NativeGroup {
    name: "net",
    entries: &[net::NATIVE_ENTRIES, net::http_parser::HTTPMETHOD_ENTRIES],
};
