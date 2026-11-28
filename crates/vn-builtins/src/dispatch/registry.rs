use crate::native_ids::{native_op_table_end, native_op_table_id};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use vn_core::op_id::{KnownOp, CORE_MODULE};
use vn_types::{NativeCtx, NativeOpEntry};

pub struct NativeGroup {
    pub name: &'static str,
    pub entries: &'static [&'static [&'static NativeOpEntry]],
}

fn op_key(module: &str, namespace: &str, symbol: &str) -> String {
    format!("{module}\u{1}{namespace}\u{1}{symbol}")
}

pub struct Registry {
    groups: Vec<&'static NativeGroup>,
    ops: Vec<&'static NativeOpEntry>,
    by_id: Vec<Option<&'static NativeOpEntry>>,
    by_name: FxHashMap<String, u64>,
    by_fn: FxHashMap<usize, &'static NativeOpEntry>,
    by_module: BTreeMap<&'static str, Vec<&'static NativeOpEntry>>,
}

impl Registry {
    pub fn new() -> Self {
        Self {
            groups: Vec::new(),
            ops: Vec::new(),
            by_id: vec![None; native_op_table_end() as usize],
            by_name: FxHashMap::default(),
            by_fn: FxHashMap::default(),
            by_module: BTreeMap::new(),
        }
    }

    pub fn standard() -> &'static Registry {
        static STANDARD: OnceLock<Registry> = OnceLock::new();
        STANDARD.get_or_init(|| {
            Registry::new()
                .with(&crate::modules::CORE)
                .with(&crate::modules::LIGHT)
                .with(&crate::modules::NET)
                .with(&crate::modules::SQLITE)
                .with(&crate::modules::COMPRESS)
                .with(&crate::modules::UI)
                .with(&crate::modules::GPU)
                .with(&crate::modules::FFI)
        })
    }

    pub fn with(mut self, group: &'static NativeGroup) -> Self {
        self.groups.push(group);
        for &entry in group.entries.iter().flat_map(|entries| entries.iter()) {
            self.register(entry);
        }
        self
    }

    fn register(&mut self, entry: &'static NativeOpEntry) {
        let key = op_key(
            entry.module_id(),
            entry.namespace_path(),
            entry.symbol_name(),
        );
        if self.by_name.contains_key(&key) {
            return;
        }
        let known = (entry.module_id() == CORE_MODULE)
            .then(|| KnownOp::from_names(entry.namespace_path(), entry.symbol_name()))
            .flatten();
        let id = match known {
            Some(op) => op.id(),
            None => native_op_table_id(
                entry.module_id(),
                entry.namespace_path(),
                entry.symbol_name(),
            )
            .unwrap_or_else(|| {
                panic!(
                    "native op {}::{}.{} is not declared by any module contract",
                    entry.module_id(),
                    entry.namespace_path(),
                    entry.symbol_name()
                )
            }),
        };
        self.ops.push(entry);
        self.by_id[id as usize] = Some(entry);
        self.by_name.insert(key, id);
        self.by_fn.entry(entry.func() as usize).or_insert(entry);
        self.by_module
            .entry(entry.module_id())
            .or_default()
            .push(entry);
    }

    pub fn group_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.groups.iter().map(|g| g.name)
    }

    pub fn ops(&self) -> &[&'static NativeOpEntry] {
        &self.ops
    }

    pub fn module_entries(&self, module: &str) -> &[&'static NativeOpEntry] {
        self.by_module.get(module).map_or(&[], Vec::as_slice)
    }

    pub fn module_ids(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.by_module.keys().copied()
    }

    pub fn has_module(&self, id: &str) -> bool {
        self.by_module.contains_key(id)
    }

    pub fn op_id(&self, module: &str, namespace: &str, symbol: &str) -> Option<u64> {
        self.by_name
            .get(&op_key(module, namespace, symbol))
            .copied()
    }

    pub fn find_entry(&self, op_id: u64) -> Option<&'static NativeOpEntry> {
        self.by_id
            .get(usize::try_from(op_id).ok()?)
            .copied()
            .flatten()
    }

    pub fn name_by_fn(&self, f: vn_types::NativeFn) -> Option<&'static str> {
        self.by_fn.get(&(f as usize)).map(|e| e.symbol_name())
    }

    pub fn check_mask(
        &self,
        mask: u64,
        f: vn_types::NativeFn,
        ctx: &dyn NativeCtx,
    ) -> Result<(), vn_types::NativeError> {
        if mask == 0 {
            return Ok(());
        }
        if ctx.capabilities().has_mask(mask) {
            return Ok(());
        }
        let (module, symbol) = self
            .by_fn
            .get(&(f as usize))
            .map(|e| (e.module_id(), e.symbol_name()))
            .unwrap_or(("unknown", "unknown"));
        for cap in [
            vn_core::sandbox::Capability::FsRead,
            vn_core::sandbox::Capability::FsWrite,
            vn_core::sandbox::Capability::NetClient,
            vn_core::sandbox::Capability::NetServer,
            vn_core::sandbox::Capability::SysEnv,
            vn_core::sandbox::Capability::SysExec,
            vn_core::sandbox::Capability::SysFfi,
            vn_core::sandbox::Capability::Ui,
        ] {
            if (mask & cap.bit()) != 0 && !ctx.has_capability(cap) {
                return Err(vn_types::NativeError::capability(
                    cap.name(),
                    format!("{module}:{symbol}"),
                ));
            }
        }
        Ok(())
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}
