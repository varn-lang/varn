mod error;
mod policy;

pub use error::ExecError;
pub use policy::Policy;

use rustc_hash::FxHashMap;
use std::rc::Rc;
use std::sync::Arc;
use vn_core::ModuleId;
use vn_types::capabilities::CapabilitySet;
use vn_types::{FunctionProto, TestEntry};
use vn_vm::loader::ModuleLoader;
use vn_vm::{Engine, Vm};

pub enum Unit<'a> {
    Module,
    Test(&'a TestEntry),
}

pub struct Program {
    pub entry_proto: Rc<FunctionProto>,
    pub precompiled: Rc<FxHashMap<ModuleId, Rc<FunctionProto>>>,
}

pub fn boot_machine(
    precompiled: Rc<FxHashMap<ModuleId, Rc<FunctionProto>>>,
    loader: Arc<dyn ModuleLoader + Send + Sync>,
    capabilities: CapabilitySet,
    trace: bool,
    engine: &'static Engine,
) -> Vm {
    let settings = vn_vm::ExecSettings::of(vn_core::env::process(), trace);
    let mut machine = Vm::new(precompiled, settings, engine).with_loader(loader);
    machine.ctx.capabilities = Rc::new(capabilities);
    vn_vm::prefill_native_modules(&mut machine);
    machine
}

pub fn enter_main(machine: &mut Vm, main_proto: Rc<FunctionProto>) -> Rc<FunctionProto> {
    let main_module_id = ModuleId::local_str(&main_proto.chunk.source_file);
    let mut export_map = FxHashMap::default();
    for (idx, name) in main_proto.export_names.iter().enumerate() {
        export_map.insert(name.clone(), idx);
    }
    let mut module_obj =
        vn_types::ModuleObj::new(main_module_id.clone(), main_proto.export_names.len());
    module_obj.export_map = export_map;
    let module_val = machine.ctx.heap.alloc_module(Rc::new(module_obj));
    machine.ctx.register_module(main_module_id, module_val);
    machine.ctx.module_exports.insert(0, module_val);
    main_proto
}

pub fn drive_entry(machine: &mut Vm, main_proto: &Rc<FunctionProto>) -> Result<(), ExecError> {
    let mut resume = |_: &mut Vm| vn_vm::BreakAction::Resume;
    match machine.drive(main_proto, &mut resume) {
        vn_vm::DriveResult::Done(_) | vn_vm::DriveResult::Stopped => Ok(()),
        vn_vm::DriveResult::Failed(e) => Err(ExecError::from(e)),
    }
}

pub fn run_unit(
    mut machine: Vm,
    entry_proto: Rc<FunctionProto>,
    policy: &Policy,
    unit: Unit<'_>,
) -> Result<(), ExecError> {
    machine.ctx.print_silent = policy.silent;
    machine.ctx.fs_root = policy.fs_root.clone();
    let main_proto = enter_main(&mut machine, entry_proto);
    if policy.trace {
        vn_core::term::terminal::tagged(
            "pipeline:execute",
            format_args!(
                "running main {}",
                main_proto.name.as_deref().unwrap_or("<main>")
            ),
        );
    }
    if let Err(failure) = drive_entry(&mut machine, &main_proto) {
        machine.abandon_heap_at_exit();
        return Err(failure);
    }
    if let Unit::Test(test) = unit
        && let Err(e) = machine.call_main_global(test.global)
    {
        machine.abandon_heap_at_exit();
        return Err(ExecError::from(e));
    }
    if policy.gc {
        eprintln!("{}", machine.gc_report());
    }
    machine.abandon_heap_at_exit();
    Ok(())
}
