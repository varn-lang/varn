use std::collections::BTreeMap;
use std::rc::Rc;
use vn_aot_rt::AotBundle;
use vn_core::ModuleId;
use vn_jit_image::image_key;
use vn_types::capabilities::CapabilitySet;
use vn_types::chunk::{Literal, PoolEntry};
use vn_types::ssa::{OsrMode, OsrRequest, SsaEntryKind};
use vn_types::{FunctionProto, ModuleGraphArtifact};
use vn_vm::loader::ModuleLoader;
use vn_vm::LoweringEnv;

mod reach;

pub struct ImageStat {
    pub module: String,
    pub function: String,
    pub resume: bool,
    pub code_bytes: usize,
}

pub fn build_bundle(
    graph: &ModuleGraphArtifact,
    loader: &dyn ModuleLoader,
    capabilities: CapabilitySet,
    triple: Option<&str>,
) -> Result<(AotBundle, Vec<ImageStat>), String> {
    let mut modules: BTreeMap<String, FunctionProto> = graph.modules.clone();
    collect_library_modules(&mut modules, loader)?;

    let required_native_modules = vn_pipeline::native_requirements::required_native_modules(
        &modules,
        vn_modules::provider::get(),
    );

    let isa = vn_jit::clif::baseline_isa(triple)?;
    let mut env = LoweringEnv::new();
    let helpers = env.helpers();
    let mut images: BTreeMap<u64, vn_jit_image::CodeImage> = BTreeMap::new();
    let mut stats = Vec::new();
    let reach = reach::analyze(&modules);
    for (module, proto) in &modules {
        lower_tree(
            module,
            proto,
            true,
            &reach,
            &isa,
            &mut env,
            &mut images,
            &mut stats,
        )?;
    }

    let bundle = AotBundle {
        entry: graph.entry_path.clone(),
        modules,
        required_native_modules,
        target: vn_jit::clif::target_identity(&isa),
        layout_hash: helpers.layout_hash(),
        capabilities,
        images: images.into_iter().collect(),
    };
    Ok((bundle, stats))
}

fn collect_library_modules(
    modules: &mut BTreeMap<String, FunctionProto>,
    loader: &dyn ModuleLoader,
) -> Result<(), String> {
    let mut pending: Vec<FunctionProto> = modules.values().cloned().collect();
    while let Some(proto) = pending.pop() {
        for spec in load_module_specs(&proto) {
            let id =
                vn_vm::exec::modules::resolve_specifier_from_path(&spec, &proto.chunk.source_file)
                    .map_err(|e| format!("cannot resolve '{spec}': {e}"))?;
            match &id {
                ModuleId::Std(_) | ModuleId::Core(_) => {}
                ModuleId::Local(_) | ModuleId::Package { .. } | ModuleId::Runtime(_) => continue,
            }
            let key = id.as_str();
            if modules.contains_key(&key) {
                continue;
            }
            let loaded = loader
                .load(&id)
                .map_err(|e| format!("cannot load '{key}': {e}"))?
                .ok_or_else(|| format!("module '{key}' has no code"))?;
            let proto: Rc<FunctionProto> = loaded;
            modules.insert(key, proto.as_ref().clone());
            pending.push(proto.as_ref().clone());
        }
    }
    Ok(())
}

fn load_module_specs(proto: &FunctionProto) -> Vec<String> {
    let mut specs = Vec::new();
    collect_specs(proto, &mut specs);
    specs
}

fn collect_specs(proto: &FunctionProto, specs: &mut Vec<String>) {
    let constants = &proto.chunk.constants;
    for instr in vn_types::bytecode::disasm::instructions(&proto.chunk) {
        if instr.op != Some(vn_core::OpCode::LoadModule) {
            continue;
        }
        for &index in &instr.constants {
            if let Some(PoolEntry::Literal(Literal::Str(spec))) = constants.get(index) {
                let spec: &str = spec;
                specs.push(spec.to_owned());
            }
        }
    }
    for entry in constants {
        if let PoolEntry::Function(nested) = entry {
            collect_specs(nested, specs);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_tree(
    module: &str,
    proto: &FunctionProto,
    root: bool,
    reach: &reach::Reachability,
    isa: &vn_jit::OwnedTargetIsa,
    env: &mut LoweringEnv,
    images: &mut BTreeMap<u64, vn_jit_image::CodeImage>,
    stats: &mut Vec<ImageStat>,
) -> Result<(), String> {
    if !root && !reach.needs(proto) {
        for entry in &proto.chunk.constants {
            if let PoolEntry::Function(nested) = entry {
                lower_tree(module, nested, false, reach, isa, env, images, stats)?;
            }
        }
        return Ok(());
    }
    let bytes = postcard::to_allocvec(proto).map_err(|e| e.to_string())?;
    let constants = env.constants(proto);
    let helpers = env.helpers();
    let name = proto.name.as_deref().unwrap_or("<module>");

    let main = vn_jit::clif::lower::lower_ungated(proto, &constants, &helpers, isa, None)
        .map_err(|reason| format!("AOT: cannot compile {name} of {module}: {reason}"))?;
    stats.push(ImageStat {
        module: module.to_owned(),
        function: name.to_owned(),
        resume: false,
        code_bytes: main.code_len(),
    });
    images.insert(image_key(&bytes, None), main);

    if (proto.is_async || proto.is_generator)
        && let Some(ssa) = proto.ssa.get()
    {
        for entry in ssa
            .secondary_entries
            .iter()
            .filter(|e| e.kind == SsaEntryKind::Resume)
        {
            let ip = entry.ip as usize;
            let request = OsrRequest {
                ip,
                mode: OsrMode::Resume,
            };
            let image =
                vn_jit::clif::lower::lower_ungated(proto, &constants, &helpers, isa, Some(request))
                    .map_err(|reason| {
                        format!("AOT: cannot compile {name} of {module} at resume {ip}: {reason}")
                    })?;
            stats.push(ImageStat {
                module: module.to_owned(),
                function: name.to_owned(),
                resume: true,
                code_bytes: image.code_len(),
            });
            images.insert(image_key(&bytes, Some(ip)), image);
        }
    }

    for entry in &proto.chunk.constants {
        if let PoolEntry::Function(nested) = entry {
            lower_tree(module, nested, false, reach, isa, env, images, stats)?;
        }
    }
    Ok(())
}

pub fn choose_stub(required: &[String]) -> Result<&'static str, String> {
    use vn_native_core::modules::{CORE, LIGHT};
    use vn_native_core::Registry;
    let min = Registry::new().with(&CORE).with(&LIGHT);
    let net = Registry::new()
        .with(&CORE)
        .with(&LIGHT)
        .with(&vn_native_net::GROUP);
    let full = Registry::new()
        .with(&CORE)
        .with(&LIGHT)
        .with(&vn_native_net::GROUP)
        .with(&vn_native_sqlite::GROUP)
        .with(&vn_native_compress::GROUP)
        .with(&vn_native_ui::GROUP)
        .with(&vn_native_gpu::GROUP)
        .with(&vn_native_ffi::GROUP);
    for (name, registry) in [
        ("vn-aot-min", &min),
        ("vn-aot-net", &net),
        ("vn-aot-full", &full),
    ] {
        if required.iter().all(|module| registry.has_module(module)) {
            return Ok(name);
        }
    }
    Err(format!(
        "no runtime links every native module the program needs: {}",
        required.join(", ")
    ))
}
