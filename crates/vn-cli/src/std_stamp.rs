use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use vn_modules::artifact::{ArtifactClass, ArtifactKind};
use vn_modules::std_root::{self, TreeModule};
use vn_modules::store::ArtifactStore;

const MTIME_RACY_WINDOW: Duration = Duration::from_secs(2);

pub fn content_stamp(root: &Path, store: &ArtifactStore) -> std::io::Result<u64> {
    let modules = std_root::tree_modules(root);
    let listing = listing_stamp(root, &modules);
    if let Some(known) = recall(store, listing) {
        return Ok(known);
    }
    let mut contents = Vec::new();
    for module in &modules {
        let bytes = std::fs::read(root.join(&module.path))?;
        contents.extend_from_slice(module.path.as_bytes());
        contents.extend_from_slice(&vn_core::fingerprint::fingerprint(&bytes).to_le_bytes());
    }
    let stamp = vn_core::fingerprint::fingerprint(&contents);
    if settled(&modules) {
        remember(store, listing, stamp);
    }
    Ok(stamp)
}

pub fn last_image(root: &Path, store: &ArtifactStore) -> Option<u64> {
    recall(store, tree_key(root))
}

pub fn remember_image(root: &Path, store: &ArtifactStore, image: u64) {
    remember(store, tree_key(root), image);
}

fn tree_key(root: &Path) -> u64 {
    vn_core::fingerprint::fingerprint(root.to_string_lossy().as_bytes())
}

fn remember(store: &ArtifactStore, key: u64, value: u64) {
    let _ = store.write(
        ArtifactKind::SourceStamps,
        ArtifactClass::Portable,
        key,
        &value.to_le_bytes(),
    );
}

fn listing_stamp(root: &Path, modules: &[TreeModule]) -> u64 {
    let mut listing = root.to_string_lossy().into_owned().into_bytes();
    for module in modules {
        let modified = module
            .modified
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        listing.extend_from_slice(module.path.as_bytes());
        listing.extend_from_slice(&module.len.to_le_bytes());
        listing.extend_from_slice(&modified.to_le_bytes());
    }
    vn_core::fingerprint::fingerprint(&listing)
}

fn recall(store: &ArtifactStore, key: u64) -> Option<u64> {
    let bytes = store.read(ArtifactKind::SourceStamps, key).ok().flatten()?;
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

fn settled(modules: &[TreeModule]) -> bool {
    let now = SystemTime::now();
    modules.iter().all(|module| {
        now.duration_since(module.modified)
            .is_ok_and(|age| age > MTIME_RACY_WINDOW)
    })
}
