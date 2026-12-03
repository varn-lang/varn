use std::path::{Path, PathBuf};
use std::time::SystemTime;

use vn_modules::artifact::{self, ArtifactClass, ArtifactKind};

const SHARDS: u64 = 64;
const GENERATION_LIMIT: u64 = 32 << 20;
const SHARD_LIMIT: u64 = GENERATION_LIMIT / SHARDS;
const GENERATIONS_KEPT: usize = 4;
const GENERATION_NAME_LEN: usize = 16;

struct DiskCodeStore {
    root: PathBuf,
}

impl DiskCodeStore {
    fn generation_dir(&self, generation: u64) -> PathBuf {
        self.root.join(format!("{generation:016x}"))
    }

    fn shard_dir(&self, generation: u64, key: u64) -> PathBuf {
        self.generation_dir(generation)
            .join(format!("{:02x}", key % SHARDS))
    }

    fn entry_name(key: u64) -> String {
        format!("{key:016x}.vnj")
    }

    fn retire_generations(&self, current: &Path) {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return;
        };
        let mut older: Vec<(SystemTime, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_name()?.to_str()?;
                let is_generation = name.len() == GENERATION_NAME_LEN
                    && name.bytes().all(|b| b.is_ascii_hexdigit());
                if !is_generation || path == current {
                    return None;
                }
                Some((entry.metadata().ok()?.modified().ok()?, path))
            })
            .collect();
        older.sort_by(|a, b| b.cmp(a));
        for (_, path) in older.into_iter().skip(GENERATIONS_KEPT - 1) {
            let _ = std::fs::remove_dir_all(path);
        }
    }

    fn evict(shard: &Path, keep: &Path) {
        let Ok(entries) = std::fs::read_dir(shard) else {
            return;
        };
        let mut files: Vec<(SystemTime, PathBuf, u64)> = entries
            .flatten()
            .filter_map(|entry| {
                let meta = entry.metadata().ok()?;
                Some((meta.modified().ok()?, entry.path(), meta.len()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.2).sum();
        if total <= SHARD_LIMIT {
            return;
        }
        files.sort();
        for (_, path, len) in files {
            if total <= SHARD_LIMIT {
                break;
            }
            if path != keep && std::fs::remove_file(path).is_ok() {
                total -= len;
            }
        }
    }
}

impl vn_runtime::CodeStore for DiskCodeStore {
    fn load(&self, generation: u64, key: u64) -> Option<Vec<u8>> {
        let path = self.shard_dir(generation, key).join(Self::entry_name(key));
        let bytes = std::fs::read(path).ok()?;
        artifact::read_artifact(ArtifactKind::JitCode, &bytes)
            .ok()
            .map(<[u8]>::to_vec)
    }

    fn store(&self, generation: u64, key: u64, payload: &[u8]) {
        let generation_dir = self.generation_dir(generation);
        let opens_generation = !generation_dir.exists();
        let shard = self.shard_dir(generation, key);
        if std::fs::create_dir_all(&shard).is_err() {
            return;
        }
        if opens_generation {
            self.retire_generations(&generation_dir);
        }
        let path = shard.join(Self::entry_name(key));
        let bytes = artifact::write_artifact(ArtifactKind::JitCode, ArtifactClass::Native, payload);
        if artifact::write_artifact_file(&path, &bytes).is_ok() {
            Self::evict(&shard, &path);
        }
    }
}

pub fn register() {
    let root = artifact::get_cache_dir().join("jit");
    vn_runtime::register_code_store(Box::leak(Box::new(DiskCodeStore { root })));
}
