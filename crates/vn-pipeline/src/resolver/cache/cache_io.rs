use super::super::graph::SourceStamp;
use std::collections::BTreeMap;
use std::sync::Arc;
use vn_modules::artifact::{ArtifactClass, ArtifactKind, Identity};
use vn_modules::store::{Area, ArtifactStore};
use vn_sem::bind::BindResult;
use vn_sem::codec::{
    deserialize_module_interface, has_portable_interface, serialize_module_interface,
};
use vn_sem::exports::ExportMap;

pub(crate) struct CachedModule {
    pub(crate) exports: ExportMap,
    pub(crate) bind: BindResult,
}

pub(super) fn cache_module_id(virtual_id: &str) -> vn_core::ModuleId {
    if vn_core::ModuleKind::of(virtual_id).is_some() {
        vn_core::ModuleId::stdlib(virtual_id)
    } else {
        vn_core::ModuleId::local_str(virtual_id)
    }
}

pub(super) fn cache_fingerprint(source: &str) -> u64 {
    vn_core::fingerprint::fingerprint(source.as_bytes())
}

fn entry_key(virtual_id: &str, fingerprint: u64) -> u64 {
    let mut stamp = fingerprint.to_le_bytes().to_vec();
    stamp.extend_from_slice(cache_module_id(virtual_id).as_str().as_bytes());
    vn_core::fingerprint::fingerprint(&stamp)
}

fn load_entry(
    identity: Identity,
    kind: ArtifactKind,
    virtual_id: &str,
    fingerprint: u64,
) -> Option<Vec<u8>> {
    ArtifactStore::new(Area::Types, identity)
        .read(kind, entry_key(virtual_id, fingerprint))
        .ok()
        .flatten()
}

fn store_entry(
    identity: Identity,
    kind: ArtifactKind,
    virtual_id: &str,
    fingerprint: u64,
    payload: &[u8],
) {
    let _ = ArtifactStore::new(Area::Types, identity).write(
        kind,
        ArtifactClass::Portable,
        entry_key(virtual_id, fingerprint),
        payload,
    );
}

fn read_manifest(identity: Identity, virtual_id: &str, source_digest: u64) -> Option<Vec<String>> {
    let payload = load_entry(
        identity,
        ArtifactKind::ImportManifest,
        virtual_id,
        source_digest,
    )?;
    postcard::from_bytes(&payload).ok()
}

fn write_manifest(identity: Identity, virtual_id: &str, source_digest: u64, deps: &[String]) {
    if let Ok(payload) = postcard::to_allocvec(deps) {
        store_entry(
            identity,
            ArtifactKind::ImportManifest,
            virtual_id,
            source_digest,
            &payload,
        );
    }
}

fn dependency_stamp(
    resolver: &super::super::module_resolver::ModuleResolver,
    dep: &str,
) -> Option<Arc<SourceStamp>> {
    let leaf = |digest| {
        Some(Arc::new(SourceStamp {
            digest,
            imports: Vec::new(),
        }))
    };
    if vn_core::ModuleKind::Core.owns(dep) || vn_core::ModuleKind::Runtime.owns(dep) {
        return leaf(0);
    }
    use vn_sem::resolver::ImportResolver;
    let image = resolver.library().image_identity();
    if image != 0 && vn_core::ModuleKind::Stdlib.owns(dep) {
        return leaf(image);
    }
    if let Some(stamp) = resolver.cached_stamp(dep) {
        return Some(stamp);
    }
    let text = resolver
        .load_source(&vn_core::ModuleId::from_canonical_str(dep))?
        .text;
    let digest = cache_fingerprint(&text);
    let stamp = Arc::new(SourceStamp {
        digest,
        imports: read_manifest(resolver.identity(), dep, digest)?,
    });
    resolver.store_stamp(dep.to_owned(), Arc::clone(&stamp));
    Some(stamp)
}

fn interface_key(
    resolver: &super::super::module_resolver::ModuleResolver,
    virtual_id: &str,
    source_digest: u64,
    deps: &[String],
) -> Option<u64> {
    let mut reached = BTreeMap::new();
    let mut pending = deps.to_vec();
    while let Some(dep) = pending.pop() {
        if dep == virtual_id || reached.contains_key(&dep) {
            continue;
        }
        let stamp = dependency_stamp(resolver, &dep)?;
        pending.extend(stamp.imports.iter().cloned());
        reached.insert(dep, stamp.digest);
    }
    let mut stamp = source_digest.to_le_bytes().to_vec();
    for (dep, digest) in reached {
        stamp.extend_from_slice(dep.as_bytes());
        stamp.extend_from_slice(&digest.to_le_bytes());
    }
    Some(vn_core::fingerprint::fingerprint(&stamp))
}

pub(crate) fn try_load_cache(
    resolver: &super::super::module_resolver::ModuleResolver,
    virtual_id: &str,
    source: &str,
) -> Option<CachedModule> {
    if resolver.is_sealing() || !has_portable_interface(virtual_id) {
        return None;
    }
    let digest = cache_fingerprint(source);
    let deps = read_manifest(resolver.identity(), virtual_id, digest)?;
    let key = interface_key(resolver, virtual_id, digest, &deps)?;
    let interface = load_entry(
        resolver.identity(),
        ArtifactKind::CheckerInterface,
        virtual_id,
        key,
    )?;
    adopt_interface(resolver, virtual_id, &interface)
}
pub(crate) fn adopt_interface(
    resolver: &super::super::module_resolver::ModuleResolver,
    virtual_id: &str,
    interface: &[u8],
) -> Option<CachedModule> {
    if !has_portable_interface(virtual_id) {
        return None;
    }
    let t = std::time::Instant::now();
    let (mut exports, mut bind) = deserialize_module_interface(interface).ok()?;
    eprintln!(
        "T adopt {virtual_id} {} bytes {:?}",
        interface.len(),
        t.elapsed()
    );
    let got = bind.source_file.as_ref();
    if got != virtual_id
        && got != vn_modules::canonical_or_original(std::path::Path::new(virtual_id))
    {
        return None;
    }
    adopt_dependencies(resolver, virtual_id, &mut bind);
    exports.table = bind.ty_table.clone();
    Some(CachedModule { exports, bind })
}

fn adopt_dependencies(
    resolver: &super::super::module_resolver::ModuleResolver,
    virtual_id: &str,
    bind: &mut BindResult,
) {
    use vn_sem::resolver::ImportResolver;
    if !resolver.begin_cache_load(virtual_id) {
        return;
    }
    for dep in bind.deps.clone() {
        if resolver.is_binding(&dep) {
            continue;
        }
        let dep_bind = if resolver.library().is_known_module(&dep) {
            resolver.stdlib_bind(&dep)
        } else {
            resolver.module_bind(&dep)
        };
        if let Some(dep_bind) = dep_bind {
            bind.interner.absorb(dep_bind.ty_table.names());
            Arc::make_mut(&mut bind.ty_table).absorb(&dep_bind.ty_table);
        }
    }
    resolver.end_cache_load(virtual_id);
}

pub(crate) fn save_to_cache(
    resolver: &super::super::module_resolver::ModuleResolver,
    virtual_id: &str,
    source: &str,
    exports: &ExportMap,
    bind: &BindResult,
) {
    use vn_sem::resolver::ImportResolver;
    if resolver.is_sealing() || !has_portable_interface(virtual_id) {
        return;
    }
    let digest = cache_fingerprint(source);
    let deps: Vec<String> = bind.deps.iter().map(ToString::to_string).collect();
    for dep in &deps {
        if vn_core::ModuleKind::of(dep).is_none() {
            let _ = resolver.module_bind(dep);
        } else if vn_core::ModuleKind::Stdlib.owns(dep) {
            let _ = resolver.stdlib_bind(dep);
        }
    }
    write_manifest(resolver.identity(), virtual_id, digest, &deps);
    resolver.store_stamp(
        virtual_id.to_owned(),
        Arc::new(SourceStamp {
            digest,
            imports: deps.clone(),
        }),
    );
    let Some(key) = interface_key(resolver, virtual_id, digest, &deps) else {
        return;
    };
    if let Ok(interface) = serialize_module_interface(exports, bind) {
        store_entry(
            resolver.identity(),
            ArtifactKind::CheckerInterface,
            virtual_id,
            key,
            &interface,
        );
    }
}
