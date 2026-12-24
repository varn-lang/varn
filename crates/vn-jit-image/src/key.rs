use vn_types::mir::CompileKind;

pub fn image_key(proto_bytes: &[u8], kind: CompileKind) -> u64 {
    let mut bytes = Vec::with_capacity(proto_bytes.len() + 9);
    bytes.extend_from_slice(proto_bytes);
    match kind {
        CompileKind::Call => {}
        CompileKind::Resume(ip) => {
            bytes.push(1);
            bytes.extend_from_slice(&(ip as u64).to_le_bytes());
        }
        CompileKind::Loops(nest) => {
            bytes.push(2);
            bytes.extend_from_slice(&u64::from(nest).to_le_bytes());
        }
    }
    vn_core::fingerprint::fingerprint(&bytes)
}
