use super::{build_module, register_globals, Registry};
use crate::registry::{spec_for, MODULE_REGISTRY};
use std::sync::Arc;
use vn_types::native_provider::NativeProvider;
use vn_types::{HostPromise, NativeCtx, NativeError, NativeFn, NativeOpEntry, VmValue};

pub struct RegistryNatives {
    registry: fn() -> &'static Registry,
}

impl RegistryNatives {
    pub const fn new(registry: fn() -> &'static Registry) -> Self {
        Self { registry }
    }
}

impl NativeProvider for RegistryNatives {
    fn find_entry(&self, op_id: u64) -> Option<&'static NativeOpEntry> {
        (self.registry)().find_entry(op_id)
    }

    fn name_by_fn(&self, f: NativeFn) -> Option<&'static str> {
        (self.registry)().name_by_fn(f)
    }

    fn check_mask(&self, mask: u64, f: NativeFn, ctx: &dyn NativeCtx) -> Result<(), NativeError> {
        (self.registry)().check_mask(mask, f, ctx)
    }

    fn native_module_ids(&self) -> Vec<&'static str> {
        (self.registry)().module_ids().collect()
    }

    fn pure_module_ids(&self) -> Vec<&'static str> {
        MODULE_REGISTRY
            .iter()
            .filter(|s| s.pure)
            .map(|s| s.id)
            .collect()
    }

    fn is_pure_module(&self, id: &str) -> bool {
        spec_for(id).is_some_and(|s| s.pure)
    }

    fn module_exports(&self, id: &str) -> &'static [&'static str] {
        spec_for(id).map_or(&[], |s| s.exports)
    }

    fn build_module(&self, id: &str, ctx: &mut dyn NativeCtx) -> Option<VmValue> {
        build_module((self.registry)(), id, ctx)
    }

    fn register_globals(
        &self,
        ctx: &mut dyn NativeCtx,
    ) -> rustc_hash::FxHashMap<Arc<str>, VmValue> {
        register_globals((self.registry)(), ctx)
    }

    fn sleep_task(&self, ms: u64) -> HostPromise {
        crate::modules::net::driver::driver();
        crate::runtime::timer::sleep_task(ms)
    }

    fn purged_timers(&self) -> u64 {
        crate::runtime::timer::purged()
    }
}
