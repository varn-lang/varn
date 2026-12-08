use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use crate::artifact::{self, ArtifactClass, ArtifactError, ArtifactKind, Identity};

const GENERATIONS_KEPT: usize = 4;
const GENERATION_NAME_LEN: usize = 16;
const USE_GRANULARITY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Jit,
    Bytecode,
    Types,
    Std,
}

impl Area {
    fn dir_name(self) -> &'static str {
        match self {
            Self::Jit => "jit",
            Self::Bytecode => "bytecode",
            Self::Types => "types",
            Self::Std => "std",
        }
    }

    fn generation_limit(self) -> u64 {
        match self {
            Self::Jit => 32 << 20,
            Self::Bytecode => 256 << 20,
            Self::Types => 128 << 20,
            Self::Std => 16 << 20,
        }
    }

    fn shards(self) -> u64 {
        match self {
            Self::Jit | Self::Bytecode | Self::Types => 64,
            Self::Std => 1,
        }
    }
}

pub struct ArtifactStore {
    identity: Identity,
    area_root: PathBuf,
    generation_root: PathBuf,
    shards: u64,
    shard_limit: u64,
}

impl ArtifactStore {
    pub fn new(area: Area, identity: Identity) -> Self {
        let area_root = artifact::get_cache_dir().join(area.dir_name());
        Self {
            identity,
            generation_root: area_root.join(format!("{:016x}", identity.0)),
            area_root,
            shards: area.shards(),
            shard_limit: area.generation_limit() / area.shards(),
        }
    }

    pub fn entry_path(&self, kind: ArtifactKind, key: u64) -> PathBuf {
        self.generation_root
            .join(format!("{:02x}", key % self.shards))
            .join(format!(
                "{}_{key:016x}.{}",
                kind as u16,
                vn_core::file_ext::ARTIFACT
            ))
    }

    pub fn read(&self, kind: ArtifactKind, key: u64) -> Result<Option<Vec<u8>>, ArtifactError> {
        let path = self.entry_path(kind, key);
        let Ok(bytes) = std::fs::read(&path) else {
            return Ok(None);
        };
        let payload = artifact::read_artifact(self.identity, kind, &bytes)?.to_vec();
        mark_used(&path);
        Ok(Some(payload))
    }

    pub fn write(
        &self,
        kind: ArtifactKind,
        class: ArtifactClass,
        key: u64,
        payload: &[u8],
    ) -> std::io::Result<()> {
        let staged = self.stage(kind, key)?;
        std::fs::write(
            &staged,
            artifact::write_artifact(self.identity, kind, class, payload),
        )?;
        self.commit(&staged, kind, key)
    }

    pub fn stage(&self, kind: ArtifactKind, key: u64) -> std::io::Result<PathBuf> {
        static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);
        let path = self.entry_path(kind, key);
        let Some(shard) = path.parent() else {
            return Err(std::io::ErrorKind::InvalidInput.into());
        };
        let opens_generation = !self.generation_root.exists();
        std::fs::create_dir_all(shard)?;
        if opens_generation {
            self.retire_generations();
        }
        Ok(path.with_extension(format!(
            "tmp{}_{}",
            std::process::id(),
            STAGE_SEQ.fetch_add(1, Ordering::Relaxed)
        )))
    }

    pub fn commit(&self, staged: &Path, kind: ArtifactKind, key: u64) -> std::io::Result<()> {
        let path = self.entry_path(kind, key);
        if let Err(e) = std::fs::rename(staged, &path) {
            let _ = std::fs::remove_file(staged);
            return Err(e);
        }
        if let Some(shard) = path.parent() {
            self.evict(shard, &path);
        }
        Ok(())
    }

    fn retire_generations(&self) {
        let Ok(entries) = std::fs::read_dir(&self.area_root) else {
            return;
        };
        let mut older: Vec<(SystemTime, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_name()?.to_str()?;
                let is_generation = name.len() == GENERATION_NAME_LEN
                    && name.bytes().all(|b| b.is_ascii_hexdigit());
                if !is_generation || path == self.generation_root {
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

    fn evict(&self, shard: &Path, keep: &Path) {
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
        if total <= self.shard_limit {
            return;
        }
        files.sort();
        for (_, path, len) in files {
            if total <= self.shard_limit {
                break;
            }
            if path != keep && std::fs::remove_file(path).is_ok() {
                total -= len;
            }
        }
    }
}

pub fn mark_used(path: &Path) {
    let now = SystemTime::now();
    let stale = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .is_ok_and(|modified| {
            now.duration_since(modified)
                .is_ok_and(|age| age > USE_GRANULARITY)
        });
    if stale && let Ok(file) = std::fs::File::options().write(true).open(path) {
        let _ = file.set_modified(now);
    }
}
