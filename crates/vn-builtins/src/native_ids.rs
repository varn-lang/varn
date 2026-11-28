use vn_core::op_id::FIRST_REGISTRY_ID;

include!(concat!(env!("OUT_DIR"), "/native_ops.generated.rs"));

pub fn native_op_table_id(module: &str, namespace: &str, symbol: &str) -> Option<u64> {
    NATIVE_OP_KEYS
        .binary_search_by(|(m, n, s)| (*m, *n, *s).cmp(&(module, namespace, symbol)))
        .ok()
        .map(|index| FIRST_REGISTRY_ID + index as u64)
}

pub fn native_op_table_end() -> u64 {
    FIRST_REGISTRY_ID + NATIVE_OP_KEYS.len() as u64
}

pub fn native_op_table_hash() -> u64 {
    let mut bytes = Vec::new();
    for (module, namespace, symbol) in NATIVE_OP_KEYS {
        for part in [module, namespace, symbol] {
            bytes.extend_from_slice(part.as_bytes());
            bytes.push(0);
        }
    }
    vn_core::fingerprint::fingerprint(&bytes)
}

pub fn native_op_id(module: &str, namespace: &str, symbol: &str) -> Option<u64> {
    if module == vn_core::op_id::CORE_MODULE
        && let Some(op) = vn_core::op_id::KnownOp::from_names(namespace, symbol)
    {
        return Some(op.id());
    }
    native_op_table_id(module, namespace, symbol)
}

pub fn native_op_module(op_id: u64) -> Option<&'static str> {
    let index = usize::try_from(op_id.checked_sub(FIRST_REGISTRY_ID)?).ok()?;
    NATIVE_OP_KEYS.get(index).map(|(module, _, _)| *module)
}
