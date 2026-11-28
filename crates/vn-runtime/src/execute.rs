use rustc_hash::FxHashMap;
use std::rc::Rc;
use vn_core::ModuleId;
use vn_machine::{ExecError, Policy, Unit};
use vn_pipeline::{Executable, Session};
use vn_types::capabilities::CapabilitySet;
use vn_types::FunctionProto;
use vn_vm::Vm;

use crate::loader::PipelineLoader;

pub fn execute(session: &Session, executable: Executable, policy: Policy) -> Result<(), ExecError> {
    execute_unit(session, &executable, policy, Unit::Module)
}

pub fn execute_unit(
    session: &Session,
    executable: &Executable,
    policy: Policy,
    unit: Unit<'_>,
) -> Result<(), ExecError> {
    let machine = boot_machine(
        session,
        Rc::clone(&executable.precompiled),
        policy.capabilities.clone(),
        policy.trace,
        crate::engines::process_engine(),
    );
    vn_machine::run_unit(
        machine,
        Rc::new(executable.entry_proto.clone()),
        &policy,
        unit,
    )
}

pub fn boot_machine(
    session: &Session,
    precompiled: Rc<FxHashMap<ModuleId, Rc<FunctionProto>>>,
    capabilities: CapabilitySet,
    trace: bool,
    engine: &'static vn_vm::Engine,
) -> Vm {
    vn_vm::install_native_provider(&crate::natives::NATIVES);
    let loader = std::sync::Arc::new(PipelineLoader::new(session.shared_resolver()));
    vn_machine::boot_machine(precompiled, loader, capabilities, trace, engine)
}
