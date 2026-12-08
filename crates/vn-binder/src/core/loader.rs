use std::sync::Arc;
use vn_sem::bind::BindResult;
use vn_sem::cores::{CoreExports, CoreMembers};
use vn_sem::resolver::ImportResolver;

pub fn is_core_file(filename: &str) -> bool {
    is_core_layer_file(filename)
}

pub fn is_core_layer_file(filename: &str) -> bool {
    if vn_core::ModuleKind::Core.owns(filename) {
        return true;
    }
    if !filename.contains("vn-builtins") {
        return false;
    }
    let mut normalized = filename.replace('\\', "/");
    normalized.make_ascii_lowercase();
    normalized.contains("/modules/core/")
}

const CORE_BASE: &str = vn_core::RuntimeErrorKind::MODULE;

pub fn module_globals(filename: &str, resolver: &dyn ImportResolver) -> Option<Arc<CoreExports>> {
    if !is_core_layer_file(filename) {
        return Some(resolver.core_exports());
    }
    (filename != CORE_BASE).then(|| Arc::new(exports_of(resolver, [CORE_BASE])))
}

pub fn merge_core_members(bind: &mut BindResult, resolver: &dyn ImportResolver) {
    let core = resolver.core_members();
    bind.interner.absorb(core.table.names());
    Arc::make_mut(&mut bind.ty_table).absorb(&core.table);
    bind.core = Some(core);
}

pub fn build_core_exports(resolver: &dyn ImportResolver) -> CoreExports {
    exports_of(resolver, resolver.library().core_module_ids())
}

fn exports_of<'a>(
    resolver: &dyn ImportResolver,
    specs: impl IntoIterator<Item = &'a str>,
) -> CoreExports {
    let mut core = CoreExports::default();
    for spec in specs {
        let exports = resolver.stdlib_exports(spec);
        core.extensions.absorb(&exports.extensions);
        let table = Arc::make_mut(&mut core.table);
        table.absorb(&exports.table);
        let origin = table.intern_name(spec);
        let mut keys: Vec<String> = exports.keys().cloned().collect();
        keys.sort();
        for k in keys {
            let Some(v) = exports.get(&k) else {
                continue;
            };
            let mut symbol = v.clone();
            symbol.origin_module = symbol.origin_module.or(Some(origin));
            core.symbols.insert(Arc::from(k.as_str()), symbol);
        }
    }
    core
}

pub fn build_core_members(resolver: &dyn ImportResolver) -> CoreMembers {
    let mut members = CoreMembers::default();
    for spec in resolver.library().core_module_ids() {
        if let Some(rb) = resolver.stdlib_bind(spec) {
            Arc::make_mut(&mut members.table).absorb(&rb.ty_table);
            let scope = rb.scopes.get(rb.global_scope);
            for (name, &sid) in &scope.bindings {
                let sym = rb.arena.get(sid);
                if !sym.type_params.is_empty() {
                    let name_rc: Arc<str> = Arc::from(rb.interner.resolve(*name));
                    let tps: Vec<Arc<str>> = sym
                        .type_params
                        .iter()
                        .map(|a| Arc::from(rb.interner.resolve(*a)))
                        .collect();
                    members.class_type_params.insert(name_rc, tps);
                }
            }

            for (k, v) in &rb.type_members.classes {
                let mut v = v.clone();
                v.backfill_effects(&rb.arena);
                v.is_builtin_or_intrinsic = true;
                members.types.classes.insert(k.clone(), v);
            }
            for (k, v) in &rb.type_members.interfaces {
                let mut v = v.clone();
                for m in v.iter_mut() {
                    m.backfill_effects(&rb.arena);
                }
                members.types.interfaces.insert(k.clone(), v);
            }
            for (k, v) in &rb.type_members.enums {
                let mut v = v.clone();
                for m in v.iter_mut() {
                    m.backfill_effects(&rb.arena);
                }
                members.types.enums.insert(k.clone(), v);
            }
            for (k, v) in &rb.type_members.namespaces {
                let mut v = v.clone();
                for m in v.iter_mut() {
                    m.backfill_effects(&rb.arena);
                }
                members.types.namespaces.insert(k.clone(), v);
            }
            for (k, v) in &rb.class_methods {
                members.class_methods.insert(k.clone(), v.clone());
            }
            for (k, v) in &rb.type_members.flattened {
                let mut v = v.clone();
                for m in v.iter_mut() {
                    m.backfill_effects(&rb.arena);
                }
                members.types.flattened.insert(k.clone(), v);
            }
            for (k, v) in &rb.class_parents {
                members.class_parents.insert(k.clone(), v.clone());
            }
        }
    }
    members
}
