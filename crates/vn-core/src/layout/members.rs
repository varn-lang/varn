use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MemberSlot {
    Field(u16),
    Method(u16),
    Accessor { get: Option<u16>, set: Option<u16> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MemberEntry {
    pub selector: u32,
    pub slot: MemberSlot,
}

pub const fn selector(name: &str) -> u32 {
    let bytes = name.as_bytes();
    let mut hash: u32 = 0x811c_9dc5;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u32;
        hash = hash.wrapping_mul(0x0100_0193);
        i += 1;
    }
    hash
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberSource {
    Field,
    Method,
}

pub fn member_table(
    entries: impl IntoIterator<Item = (Arc<str>, u16, MemberSource)>,
) -> Result<Vec<MemberEntry>, (Arc<str>, Arc<str>)> {
    let mut named: Vec<(Arc<str>, MemberSlot)> = Vec::new();
    for (key, slot, source) in entries {
        match crate::AccessorKind::of_key(&key) {
            Some((kind, name)) => {
                let position = named.iter().position(|(n, _)| n.as_ref() == name);
                let held = position.map(|at| named[at].1);
                let (mut get, mut set) = match held {
                    Some(MemberSlot::Accessor { get, set }) => (get, set),
                    Some(MemberSlot::Field(_) | MemberSlot::Method(_)) | None => (None, None),
                };
                match kind {
                    crate::AccessorKind::Get => get = Some(slot),
                    crate::AccessorKind::Set => set = Some(slot),
                }
                let merged = MemberSlot::Accessor { get, set };
                match position {
                    Some(at) => named[at].1 = merged,
                    None => named.push((Arc::from(name), merged)),
                }
            }
            None => named.push((
                key,
                match source {
                    MemberSource::Field => MemberSlot::Field(slot),
                    MemberSource::Method => MemberSlot::Method(slot),
                },
            )),
        }
    }
    let mut table: Vec<(MemberEntry, Arc<str>)> = named
        .into_iter()
        .map(|(name, slot)| {
            (
                MemberEntry {
                    selector: selector(&name),
                    slot,
                },
                name,
            )
        })
        .collect();
    table.sort_by_key(|(entry, _)| entry.selector);
    if let Some(pair) = table
        .windows(2)
        .find(|pair| pair[0].0.selector == pair[1].0.selector)
    {
        return Err((pair[0].1.clone(), pair[1].1.clone()));
    }
    Ok(table.into_iter().map(|(entry, _)| entry).collect())
}
