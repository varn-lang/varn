mod engines;
mod execute;
mod loader;
pub mod natives;

pub use engines::{engine_for, process_engine, INTERPRETED, JIT};
pub use execute::{boot_machine, execute, execute_unit};
pub use loader::PipelineLoader;
pub use vn_machine::{enter_main, ExecError, Policy, Unit};
pub use vn_tier::{register_code_store, CodeStore};
pub use vn_vm::VM_STACK_BYTES as STACK_BYTES;

pub mod debug {
    pub use vn_vm::debug::{
        build_break_table, pcs_for_line, snapshot_frames, snapshot_vars, StepKind, StepState,
    };
    pub use vn_vm::{BreakAction, DriveResult, FrameInfo, Vm};
}

pub fn configure_process(settings: &vn_core::env::Settings) {
    vn_vm::configure_process(settings);
    vn_tier::configure(settings.jit_cache);
}

pub fn report_alloc_profile() {
    vn_vm::alloc_profile::report();
}

pub fn jit_helpers() -> vn_jit_image::JitHelpers {
    vn_vm::jit::table_build::build_jit_helpers(&vn_vm::ExecSettings::of(
        vn_core::env::process(),
        false,
    ))
}

pub fn jit_enabled() -> bool {
    !vn_core::env::process().no_jit && vn_jit::clif::enabled()
}
