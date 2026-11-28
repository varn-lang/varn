use vn_types::NativeGroup;

#[path = "modules/runtime/sqlite/sqlite.rs"]
pub mod sqlite;

pub static GROUP: NativeGroup = NativeGroup {
    name: "sqlite",
    entries: &[sqlite::NATIVE_ENTRIES],
};
