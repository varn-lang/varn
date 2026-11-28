use super::{
    all_native_module_ids, check_native_mask, find_native_op_entry, native_op_name_by_fn,
    register_globals_vm,
};
use crate::registry::{spec_for, MODULE_REGISTRY};
use std::sync::Arc;
use vn_types::native_provider::NativeProvider;
use vn_types::{HostPromise, NativeCtx, NativeError, NativeFn, NativeOpEntry, VmValue};

pub struct BuiltinNatives;

pub static NATIVES: BuiltinNatives = BuiltinNatives;

impl NativeProvider for BuiltinNatives {
    fn find_entry(&self, op_id: u64) -> Option<&'static NativeOpEntry> {
        find_native_op_entry(op_id)
    }

    fn name_by_fn(&self, f: NativeFn) -> Option<&'static str> {
        native_op_name_by_fn(f)
    }

    fn check_mask(&self, mask: u64, f: NativeFn, ctx: &dyn NativeCtx) -> Result<(), NativeError> {
        check_native_mask(mask, f, ctx)
    }

    fn native_module_ids(&self) -> Vec<&'static str> {
        all_native_module_ids().collect()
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
        crate::modules::build_module(id, ctx)
    }

    fn register_globals(
        &self,
        ctx: &mut dyn NativeCtx,
    ) -> rustc_hash::FxHashMap<Arc<str>, VmValue> {
        register_globals_vm(ctx)
    }

    fn sleep_task(&self, ms: u64) -> HostPromise {
        crate::modules::net::driver::driver();
        crate::runtime::timer::sleep_task(ms)
    }

    fn purged_timers(&self) -> u64 {
        crate::runtime::timer::purged()
    }
}
