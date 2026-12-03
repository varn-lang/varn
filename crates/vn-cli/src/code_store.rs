use vn_modules::artifact::{ArtifactClass, ArtifactKind};
use vn_modules::store::{Area, ArtifactStore};

struct DiskCodeStore;

impl vn_runtime::CodeStore for DiskCodeStore {
    fn load(&self, generation: u64, key: u64) -> Option<Vec<u8>> {
        ArtifactStore::open(Area::Jit, generation)
            .read(ArtifactKind::JitCode, key)
            .ok()
            .flatten()
    }

    fn store(&self, generation: u64, key: u64, payload: &[u8]) {
        let _ = ArtifactStore::open(Area::Jit, generation).write(
            ArtifactKind::JitCode,
            ArtifactClass::Native,
            key,
            payload,
        );
    }
}

pub fn register() {
    vn_runtime::register_code_store(&DiskCodeStore);
}
