mod engines;
mod execute;
mod loader;
pub mod natives;

pub use engines::{engine_for, process_engine, INTERPRETED, JIT};
pub use execute::{boot_machine, execute, execute_unit};
pub use loader::PipelineLoader;
pub use vn_machine::{drive_entry, enter_main, ExecError, Policy, Unit};
pub use vn_tier::{register_code_store, CodeStore};
pub use vn_vm::Vm;
pub use vn_vm::VM_STACK_BYTES as STACK_BYTES;

pub mod debug {
    pub use vn_vm::debug::{
        build_break_table, pcs_for_line, snapshot_children, snapshot_frames, snapshot_globals,
        snapshot_vars, DebugVar, Debugger, SharedDebug, StepKind, StepState, StopReason,
    };
    pub use vn_vm::exec::ExecCtx;
    pub use vn_vm::Vm;
}

pub fn configure_process(settings: &vn_core::env::Settings, jit_cache: vn_core::env::JitCacheMode) {
    vn_vm::configure_process(settings);
    vn_tier::configure(jit_cache);
}

pub fn jit_cache_mode() -> vn_core::env::JitCacheMode {
    vn_tier::jit_cache_mode()
}

pub fn report_alloc_profile() {
    vn_vm::alloc_profile::report();
}

pub fn jit_helpers() -> vn_jit_image::JitHelpers {
    tier_setup().helpers
}

pub struct TierSetup {
    pub helpers: vn_jit_image::JitHelpers,
    pub tier_loop: u32,
    pub tier_straight: u32,
}

pub fn tier_setup() -> TierSetup {
    let settings = vn_vm::ExecSettings::of(vn_core::env::process(), false);
    TierSetup {
        helpers: vn_vm::jit::table_build::build_jit_helpers(&settings),
        tier_loop: settings.tier_loop,
        tier_straight: settings.tier_straight,
    }
}

pub fn jit_enabled() -> bool {
    !vn_core::env::process().no_jit && vn_jit::clif::enabled()
}
