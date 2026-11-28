use crate::{HostPromise, NativeCtx, NativeError, NativeFn, NativeOpEntry, VmValue};
use std::sync::Arc;

pub trait NativeProvider: Sync {
    fn find_entry(&self, op_id: u64) -> Option<&'static NativeOpEntry>;

    fn name_by_fn(&self, f: NativeFn) -> Option<&'static str>;

    fn check_mask(&self, mask: u64, f: NativeFn, ctx: &dyn NativeCtx) -> Result<(), NativeError>;

    fn native_module_ids(&self) -> Vec<&'static str>;

    fn pure_module_ids(&self) -> Vec<&'static str>;

    fn is_pure_module(&self, id: &str) -> bool;

    fn module_exports(&self, id: &str) -> &'static [&'static str];

    fn build_module(&self, id: &str, ctx: &mut dyn NativeCtx) -> Option<VmValue>;

    fn register_globals(&self, ctx: &mut dyn NativeCtx)
        -> rustc_hash::FxHashMap<Arc<str>, VmValue>;

    fn sleep_task(&self, ms: u64) -> HostPromise;

    fn purged_timers(&self) -> u64;
}

pub struct NativeGroup {
    pub name: &'static str,
    pub entries: &'static [&'static [&'static NativeOpEntry]],
}
