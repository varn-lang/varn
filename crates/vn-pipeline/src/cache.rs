use crate::{ModuleResolver, PipelineError};
use std::collections::BTreeMap;
use std::path::Path;
use vn_modules::artifact::{ArtifactClass, ArtifactKind, Identity};
use vn_modules::store::{Area, ArtifactStore};
use vn_sem::resolver::ImportResolver;
use vn_types::{CompiledProgram, ImportResolution, ModuleDiagnostics};

type PipelineResult<T> = Result<T, PipelineError>;

fn bytecode_store(identity: Identity) -> ArtifactStore {
    ArtifactStore::new(Area::Bytecode, identity)
}

pub fn compile_cache_key(resolver: &ModuleResolver, file_path: &str) -> u64 {
    let canonical = vn_modules::canonical_or_original(Path::new(file_path));
    let std_identity = resolver.library().image_identity();
    let mut stamp = std_identity.to_le_bytes().to_vec();
    stamp.extend_from_slice(canonical.as_bytes());
    vn_core::fingerprint::fingerprint(&stamp)
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CacheEntry {
    pub source_hashes: BTreeMap<String, u64>,
    pub resolutions: Vec<ImportResolution>,
    pub warnings: Vec<ModuleDiagnostics>,
    pub program: CompiledProgram,
}

pub enum CacheLookup {
    Hit(CacheEntry),
    Absent,
    Stale(String),
}

pub fn load_cached_program(
    resolver: &ModuleResolver,
    key: u64,
    entry_source: &str,
) -> Result<CacheLookup, String> {
    let Some(payload) = bytecode_store(resolver.identity())
        .read(ArtifactKind::CachedProgram, key)
        .map_err(|e| e.to_string())?
    else {
        return Ok(CacheLookup::Absent);
    };

    let entry: CacheEntry = postcard::from_bytes(&payload).map_err(|e| e.to_string())?;

    match entry.source_hashes.get(&entry.program.entry_path) {
        Some(&cached_hash) => {
            let current_hash = vn_core::fingerprint::fingerprint(entry_source.as_bytes());
            if cached_hash != current_hash {
                return Ok(CacheLookup::Stale("el fuente de entrada cambió".to_owned()));
            }
        }
        None => {
            return Ok(CacheLookup::Stale(
                "el artefacto no registra hash de la entrada".to_owned(),
            ));
        }
    }

    for resolution in &entry.resolutions {
        let current = crate::module_precompile::resolve_import_specifier(
            resolver.library(),
            &resolution.specifier,
            Path::new(&resolution.from_dir),
        );
        if current.as_ref() != Ok(&resolution.target) {
            return Ok(CacheLookup::Stale(format!(
                "el import {} ya no resuelve igual",
                resolution.specifier
            )));
        }
    }

    for (path, &cached_hash) in &entry.source_hashes {
        if path == &entry.program.entry_path {
            continue;
        }

        match resolver.read_text(path) {
            Ok(src) => {
                let current_hash = vn_core::fingerprint::fingerprint(src.as_bytes());
                if cached_hash != current_hash {
                    return Ok(CacheLookup::Stale(format!("la dependencia {path} cambió")));
                }
            }
            Err(e) => {
                return Ok(CacheLookup::Stale(format!(
                    "la dependencia {path} no se pudo leer: {e}"
                )));
            }
        }
    }

    Ok(CacheLookup::Hit(entry))
}

pub fn store_cached_program(
    identity: Identity,
    key: u64,
    entry: &CacheEntry,
) -> PipelineResult<()> {
    let payload = postcard::to_allocvec(entry).map_err(|e| {
        PipelineError::internal(format!("cannot serialize the compiled program: {e}"))
    })?;
    bytecode_store(identity)
        .write(
            ArtifactKind::CachedProgram,
            ArtifactClass::Portable,
            key,
            &payload,
        )
        .map_err(|e| PipelineError::internal(format!("cannot write the compile cache: {e}")))
}
