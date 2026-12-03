use crate::PipelineError;
use std::path::Path;
use vn_modules::artifact::{ArtifactClass, ArtifactKind};
use vn_modules::store::{Area, ArtifactStore};
use vn_types::ModuleGraphArtifact;

type PipelineResult<T> = Result<T, PipelineError>;

fn bytecode_store() -> ArtifactStore {
    ArtifactStore::open(
        Area::Bytecode,
        u64::from(vn_modules::artifact::compiler_identity()),
    )
}

pub fn compile_cache_key(file_path: &str) -> u64 {
    let canonical = vn_modules::canonical_or_original(Path::new(file_path));
    let std_identity = vn_modules::provider::get().map_or(0, |p| p.image_identity());
    let mut stamp = std_identity.to_le_bytes().to_vec();
    stamp.extend_from_slice(canonical.as_bytes());
    vn_core::fingerprint::fingerprint(&stamp)
}

pub enum CacheLookup {
    Hit(ModuleGraphArtifact),
    Absent,
    Stale(String),
}

pub fn load_cached_graph(key: u64, entry_source: &str) -> Result<CacheLookup, String> {
    let Some(payload) = bytecode_store()
        .read(ArtifactKind::ModuleGraph, key)
        .map_err(|e| e.to_string())?
    else {
        return Ok(CacheLookup::Absent);
    };

    let graph: ModuleGraphArtifact = postcard::from_bytes(&payload).map_err(|e| e.to_string())?;

    match graph.source_hashes.get(&graph.entry_path) {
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

    for resolution in &graph.resolutions {
        let current = crate::module_precompile::resolve_import_specifier(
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

    for (path, &cached_hash) in &graph.source_hashes {
        if path == &graph.entry_path {
            continue;
        }

        match vn_modules::loader::read_module_text(path) {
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

    Ok(CacheLookup::Hit(graph))
}

pub fn store_cached_graph(key: u64, graph: &ModuleGraphArtifact) -> PipelineResult<()> {
    let payload = postcard::to_allocvec(graph)
        .map_err(|e| PipelineError::internal(format!("cannot serialize the module graph: {e}")))?;
    bytecode_store()
        .write(
            ArtifactKind::ModuleGraph,
            ArtifactClass::Portable,
            key,
            &payload,
        )
        .map_err(|e| PipelineError::internal(format!("cannot write the compile cache: {e}")))
}
