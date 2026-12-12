mod bundle;
mod platform;
mod tiering;

pub use bundle::{AotBundle, AppendedTrailer, Carrier, APPENDED_TRAILER};
pub use platform::Platform;
pub use tiering::ImageTiering;

use rustc_hash::FxHashMap;
use std::rc::Rc;
use std::sync::Arc;
use vn_core::ModuleId;
use vn_machine::{Policy, Unit};
use vn_modules::artifact::Toolchain;
use vn_native_core::{Registry, RegistryNatives};
use vn_types::FunctionProto;
use vn_vm::loader::{ModuleError, ModuleLoader};
use vn_vm::{Engine, NATIVE_DRIVER};

struct ClosedWorld;

impl ModuleLoader for ClosedWorld {
    fn resolve(&self, specifier: &str, _from: &ModuleId) -> Result<ModuleId, ModuleError> {
        Err(ModuleError::new(format!(
            "module '{specifier}' is not part of this executable"
        )))
    }

    fn load(&self, _id: &ModuleId) -> Result<Option<Rc<FunctionProto>>, ModuleError> {
        Ok(None)
    }

    fn may_import_host(&self, source_file: &str) -> bool {
        matches!(
            vn_modules::layer::Layer::of_module(source_file),
            vn_modules::layer::Layer::Std
        )
    }
}

pub fn run(
    toolchain: Toolchain,
    registry: fn() -> &'static Registry,
    carrier: &'static dyn Carrier,
) -> i32 {
    let settings = vn_core::env::install_from_process_or_exit();
    vn_vm::configure_process(settings);
    let natives: &'static RegistryNatives = Box::leak(Box::new(RegistryNatives::new(registry)));
    vn_vm::install_native_provider(natives);
    let spawned = std::thread::Builder::new()
        .stack_size(vn_vm::VM_STACK_BYTES)
        .spawn(move || start(toolchain, registry, carrier));
    match spawned.map(|handle| handle.join()) {
        Ok(Ok(code)) => code,
        Ok(Err(_)) | Err(_) => 1,
    }
}

fn start(toolchain: Toolchain, registry: fn() -> &'static Registry, carrier: &dyn Carrier) -> i32 {
    let bundle = match carrier.read(toolchain.runtime) {
        Ok(Some(bundle)) => bundle,
        Ok(None) => {
            eprintln!("this runtime carries no program");
            return 2;
        }
        Err(reason) => {
            eprintln!("the program attached to this executable is corrupt: {reason}");
            return 2;
        }
    };
    if let Err(reason) = check(&bundle, registry()) {
        eprintln!("cannot start: {reason}");
        return 2;
    }
    execute(bundle)
}

fn target_matches_host(target: &str) -> bool {
    Platform::parse(target.split(';').next().unwrap_or_default()).is_host()
}

fn check(bundle: &AotBundle, registry: &Registry) -> Result<(), String> {
    if !target_matches_host(&bundle.target) {
        return Err(format!(
            "the program was compiled for {}, not for {}",
            Platform::parse(bundle.target.split(';').next().unwrap_or_default()).label(),
            Platform::host().label()
        ));
    }
    if !bundle.cpu.host_supports() {
        return Err(format!(
            "the program needs a {} processor, which this machine is not",
            bundle.cpu.name()
        ));
    }
    if bundle.layout_hash != vn_vm::helper_layout_hash() {
        return Err("the program was built against another runtime layout".to_owned());
    }
    let missing: Vec<&str> = bundle
        .required_native_modules
        .iter()
        .map(String::as_str)
        .filter(|module| !registry.has_module(module))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "native modules not linked into this runtime: {}",
            missing.join(", ")
        ));
    }
    Ok(())
}

fn execute(mut bundle: AotBundle) -> i32 {
    let images = bundle.image_index();
    let tiering: &'static ImageTiering = Box::leak(Box::new(ImageTiering::new(images)));
    let engine: &'static Engine = Box::leak(Box::new(Engine {
        driver: &NATIVE_DRIVER,
        tiering,
    }));
    let Some(entry_proto) = bundle.modules.remove(&bundle.entry) else {
        eprintln!("the program has no entry module");
        return 2;
    };
    let mut precompiled: FxHashMap<ModuleId, Rc<FunctionProto>> = FxHashMap::default();
    for (key, proto) in bundle.modules {
        precompiled.insert(ModuleId::from_canonical_str(&key), Rc::new(proto));
    }
    let machine = vn_machine::boot_machine(
        Rc::new(precompiled),
        Arc::new(ClosedWorld),
        bundle.capabilities.clone(),
        false,
        engine,
    );
    let policy = Policy::new(bundle.capabilities);
    match vn_machine::run_unit(machine, Rc::new(entry_proto), &policy, Unit::Module) {
        Ok(()) => 0,
        Err(failure) => {
            eprintln!("{failure}");
            1
        }
    }
}
