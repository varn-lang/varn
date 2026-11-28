pub fn image_key(proto_bytes: &[u8], osr_ip: Option<usize>) -> u64 {
    let mut bytes = Vec::with_capacity(proto_bytes.len() + 9);
    bytes.extend_from_slice(proto_bytes);
    if let Some(ip) = osr_ip {
        bytes.push(1);
        bytes.extend_from_slice(&(ip as u64).to_le_bytes());
    }
    vn_core::fingerprint::fingerprint(&bytes)
}
