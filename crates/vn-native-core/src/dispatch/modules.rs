use super::Registry;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_types::{EntryKind, NativeCtx, VmValue};

fn resolve_ns(
    root: VmValue,
    ns_path: &str,
    ctx: &mut dyn NativeCtx,
    cache: &mut FxHashMap<String, VmValue>,
) -> VmValue {
    let parts: Vec<&str> = if ns_path.contains(':') {
        ns_path.split(':').filter(|p| !p.is_empty()).collect()
    } else {
        ns_path.split('.').filter(|p| !p.is_empty()).collect()
    };

    let mut path_key = String::new();
    let mut current = root;

    for part in parts {
        let child_key = if path_key.is_empty() {
            part.to_string()
        } else {
            format!("{}.{}", path_key, part)
        };

        if let Some(&existing) = cache.get(&child_key) {
            current = existing;
        } else {
            let child = ctx.get_field(current, part).unwrap_or_else(|| {
                let new_obj = ctx.alloc_object();
                ctx.set_field(current, part, new_obj);
                new_obj
            });
            cache.insert(child_key.clone(), child);
            current = child;
        }
        path_key = child_key;
    }
    current
}

pub fn build_module(registry: &Registry, id: &str, ctx: &mut dyn NativeCtx) -> Option<VmValue> {
    let entries = registry.module_entries(id);
    if entries.is_empty() {
        return None;
    }

    let root = ctx.alloc_object();
    let mut ns_cache = FxHashMap::default();

    for &entry in entries {
        let symbol = entry.symbol_name();
        let ns_path = entry.namespace_path();

        let target = if ns_path.is_empty() {
            root
        } else {
            resolve_ns(root, ns_path, ctx, &mut ns_cache)
        };

        let val = match entry.entry_kind {
            EntryKind::ClassDef => (entry.callee.func)(ctx, &[])
                .into_result()
                .unwrap_or(VmValue::null()),
            EntryKind::InstanceMethod
            | EntryKind::StaticMethod
            | EntryKind::InstanceGetter
            | EntryKind::StaticGetter
            | EntryKind::Constructor => continue,
            EntryKind::Function => ctx.alloc_fn(entry.callee.func, symbol, entry.callee.mask),
        };

        ctx.set_field(target, symbol, val);
    }

    Some(ctx.finalize(root))
}

const FLOAT_CONSTANTS: &[(&str, f64)] = &[("Infinity", f64::INFINITY), ("NaN", f64::NAN)];

pub fn register_globals(
    registry: &Registry,
    ctx: &mut dyn NativeCtx,
) -> rustc_hash::FxHashMap<Arc<str>, VmValue> {
    let mut out = rustc_hash::FxHashMap::default();
    for (name, value) in FLOAT_CONSTANTS {
        out.insert(Arc::from(*name), VmValue::from_f64(*value));
    }

    if let Some(globals_nv) = build_module(registry, "globals", ctx) {
        collect_module_fields(registry, "globals", globals_nv, ctx, &mut out);
    }
    if let Some(core_nv) = build_module(registry, "core", ctx) {
        out.insert(Arc::from("core"), core_nv);
    }
    out
}

fn collect_module_fields(
    registry: &Registry,
    module_id: &str,
    module_nv: VmValue,
    ctx: &dyn NativeCtx,
    out: &mut rustc_hash::FxHashMap<Arc<str>, VmValue>,
) {
    for entry in registry.module_entries(module_id) {
        if !entry.namespace_path().is_empty() {
            continue;
        }
        let symbol = entry.symbol_name();
        if let Some(v) = ctx.get_field(module_nv, symbol) {
            out.insert(Arc::from(symbol), v);
        }
    }
}
