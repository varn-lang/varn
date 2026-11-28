#![allow(unused_crate_dependencies)]
use std::rc::Rc;
use std::sync::Arc;
use vn_types::native_provider::NativeProvider;
use vn_types::{HostPromise, NativeCtx, NativeError, NativeFn, NativeOpEntry, VmValue};
use vn_vm::{Engine, ExecSettings, Vm, NATIVE_DRIVER, NO_TIERING};

struct NoNatives;

impl NativeProvider for NoNatives {
    fn find_entry(&self, _op_id: u64) -> Option<&'static NativeOpEntry> {
        None
    }

    fn name_by_fn(&self, _f: NativeFn) -> Option<&'static str> {
        None
    }

    fn check_mask(
        &self,
        _mask: u64,
        _f: NativeFn,
        _ctx: &dyn NativeCtx,
    ) -> Result<(), NativeError> {
        Ok(())
    }

    fn native_module_ids(&self) -> Vec<&'static str> {
        Vec::new()
    }

    fn pure_module_ids(&self) -> Vec<&'static str> {
        Vec::new()
    }

    fn is_pure_module(&self, _id: &str) -> bool {
        false
    }

    fn module_exports(&self, _id: &str) -> &'static [&'static str] {
        &[]
    }

    fn build_module(&self, _id: &str, _ctx: &mut dyn NativeCtx) -> Option<VmValue> {
        None
    }

    fn register_globals(
        &self,
        ctx: &mut dyn NativeCtx,
    ) -> rustc_hash::FxHashMap<Arc<str>, VmValue> {
        vn_core::abi::NATIVE_GLOBALS
            .iter()
            .map(|global| (Arc::from(global.name), ctx.alloc_object()))
            .collect()
    }

    fn sleep_task(&self, _ms: u64) -> HostPromise {
        HostPromise::pending()
    }

    fn purged_timers(&self) -> u64 {
        0
    }
}

static NO_NATIVES: NoNatives = NoNatives;

static ENGINE: Engine = Engine {
    driver: &NATIVE_DRIVER,
    tiering: &NO_TIERING,
};

fn main() {
    std::thread::Builder::new()
        .stack_size(vn_vm::VM_STACK_BYTES)
        .spawn(run)
        .expect("vm thread")
        .join()
        .expect("vm thread panicked");
}

fn run() {
    vn_vm::install_native_provider(&NO_NATIVES);
    vn_vm::configure_process(vn_core::env::install_from_process_or_exit());
    let mut vm = Vm::new(
        Rc::new(rustc_hash::FxHashMap::default()),
        ExecSettings::default(),
        &ENGINE,
    );
    println!("rt_link: collected {}", vm.collect_gc());
}
