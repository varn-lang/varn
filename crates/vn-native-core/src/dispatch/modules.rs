use super::Registry;
use std::sync::Arc;
use vn_types::{EntryKind, NativeCtx, VmValue};

enum Member<'a> {
    Value(VmValue),
    Nested(Namespace<'a>),
}

#[derive(Default)]
struct Namespace<'a> {
    members: Vec<(&'a str, Member<'a>)>,
}

impl<'a> Namespace<'a> {
    fn put(&mut self, name: &'a str, value: VmValue) {
        self.members.push((name, Member::Value(value)));
    }

    fn at(&mut self, path: &'a str) -> Option<&mut Self> {
        let separator = if path.contains(':') { ':' } else { '.' };
        path.split(separator)
            .filter(|part| !part.is_empty())
            .try_fold(self, |namespace, part| namespace.child(part))
    }

    fn child(&mut self, name: &'a str) -> Option<&mut Self> {
        let at = match self.members.iter().position(|(known, _)| *known == name) {
            Some(at) => at,
            None => {
                self.members
                    .push((name, Member::Nested(Namespace::default())));
                self.members.len() - 1
            }
        };
        match &mut self.members[at].1 {
            Member::Nested(namespace) => Some(namespace),
            Member::Value(_) => None,
        }
    }

    fn build(self, ctx: &mut dyn NativeCtx) -> VmValue {
        let fields: Vec<(&str, VmValue)> = self
            .members
            .into_iter()
            .map(|(name, member)| match member {
                Member::Value(value) => (name, value),
                Member::Nested(namespace) => (name, namespace.build(ctx)),
            })
            .collect();
        ctx.alloc_object(&fields)
    }
}

pub fn build_module(registry: &Registry, id: &str, ctx: &mut dyn NativeCtx) -> Option<VmValue> {
    let entries = registry.module_entries(id);
    if entries.is_empty() {
        return None;
    }

    let mut root = Namespace::default();

    for &entry in entries {
        let symbol = entry.symbol_name();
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

        if let Some(namespace) = root.at(entry.namespace_path()) {
            namespace.put(symbol, val);
        }
    }

    let built = root.build(ctx);
    Some(ctx.finalize(built))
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
