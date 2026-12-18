use super::*;

pub(super) fn declared_units(
    library: &Library,
    ids: Vec<&'static str>,
) -> Result<Vec<ImageUnit>, String> {
    ids.into_iter()
        .map(|id| {
            let spec = library
                .spec_for(id)
                .ok_or_else(|| format!("module without spec: {id}"))?;
            let source = library
                .module(id)
                .map(|m| m.source)
                .ok_or_else(|| format!("module without source: {id}"))?;
            only_declares(id, source)?;
            Ok(ImageUnit {
                id: id.to_owned(),
                path: spec.vn_source.to_owned(),
                source: source.to_owned(),
                pure: spec.pure,
                imports: Vec::new(),
            })
        })
        .collect()
}

pub(super) fn std_units(
    sources: Vec<SourceModule>,
    previous: Option<&StdImage>,
) -> Result<Vec<ImageUnit>, String> {
    let mut units = Vec::new();
    let mut failures = String::new();
    for module in sources {
        let source = module.source;
        let imports = recorded_imports(previous, &module.id, &source)
            .map_or_else(|| imports_of(&module.id, &source), Ok);
        match imports {
            Ok(imports) => units.push(ImageUnit {
                pure: !imports
                    .iter()
                    .any(|spec| vn_core::ModuleKind::Runtime.owns(spec)),
                id: module.id,
                path: module.path,
                source,
                imports,
            }),
            Err(e) => failures.push_str(&format!("\n{e}")),
        }
    }
    if failures.is_empty() {
        Ok(units)
    } else {
        Err(failures)
    }
}

pub(super) fn inputs_of(unit: &ImageUnit, units: &BTreeMap<&str, &ImageUnit>) -> u64 {
    let mut reached: BTreeMap<&str, &ImageUnit> = BTreeMap::new();
    reached.insert(&unit.id, unit);
    let mut pending: Vec<&str> = unit.imports.iter().map(String::as_str).collect();
    while let Some(specifier) = pending.pop() {
        if reached.contains_key(specifier)
            || vn_core::ModuleKind::Runtime.owns(specifier)
            || vn_core::ModuleKind::Core.owns(specifier)
        {
            continue;
        }
        let Some(dependency) = units.get(specifier) else {
            reached.extend(units.iter().map(|(id, unit)| (*id, *unit)));
            break;
        };
        reached.insert(&dependency.id, dependency);
        pending.extend(dependency.imports.iter().map(String::as_str));
    }
    let mut stamp = unit.id.clone().into_bytes();
    for (id, dependency) in reached {
        stamp.extend_from_slice(id.as_bytes());
        stamp.extend_from_slice(
            &vn_core::fingerprint::fingerprint(dependency.source.as_bytes()).to_le_bytes(),
        );
    }
    vn_core::fingerprint::fingerprint(&stamp)
}

pub(super) fn compile_stdlib_image(
    sources: Vec<SourceModule>,
    session: &crate::ModuleResolver,
    previous: Option<&StdImage>,
) -> Result<Vec<u8>, String> {
    let mut units = declared_units(session.library(), session.library().core_module_ids())?;
    units.extend(declared_units(
        session.library(),
        session.library().runtime_module_ids(),
    )?);
    units.extend(std_units(sources, previous)?);
    let by_id: BTreeMap<&str, &ImageUnit> =
        units.iter().map(|unit| (unit.id.as_str(), unit)).collect();

    let mut compiled = Vec::with_capacity(units.len());
    let mut changed = Vec::new();
    for unit in &units {
        let inputs = inputs_of(unit, &by_id);
        match previous
            .and_then(|image| image.module(&unit.id))
            .filter(|module| module.inputs == inputs)
        {
            Some(module) => {
                if !module.interface.is_empty() {
                    session.reuse_interface(&unit.id, module.interface);
                }
                compiled.push((unit, inputs, Compiled::carried_from(&module)));
            }
            None => changed.push((unit, inputs)),
        }
    }

    let core_snapshot = vn_sem::cores::encode_core_snapshot(
        &vn_sem::resolver::ImportResolver::core_exports(session),
        &vn_sem::resolver::ImportResolver::core_members(session),
    )?;

    let mut pending = Vec::with_capacity(changed.len());
    let mut failures = String::new();
    for (unit, inputs) in changed {
        match analyze_unit(unit, session) {
            Ok(analyzed) => pending.push((inputs, analyzed)),
            Err(e) => failures.push_str(&format!("\n{e}")),
        }
    }
    let lowered = on_every_core(&pending, |(_, analyzed)| lower_unit(analyzed, session))?;
    for ((inputs, analyzed), result) in pending.iter().zip(lowered) {
        match result {
            Ok(done) => compiled.push((analyzed.unit, *inputs, done)),
            Err(e) => failures.push_str(&format!("\n{e}")),
        }
    }
    if !failures.is_empty() {
        return Err(failures);
    }

    let imports: Vec<String> = compiled
        .iter()
        .map(|(unit, _, _)| unit.imports.join("\n"))
        .collect();
    let modules = compiled
        .iter()
        .zip(&imports)
        .map(|((unit, inputs, done), imports)| ImageModule {
            id: &unit.id,
            path: &unit.path,
            pure: unit.pure,
            interface: &done.interface,
            bytecode: &done.bytecode,
            templates: &done.templates,
            source: &unit.source,
            inputs: *inputs,
            imports,
        })
        .collect();
    Ok(vn_modules::std_image::write_image(
        session.identity(),
        env!("CARGO_PKG_VERSION"),
        vn_core::HOST_API_VERSION,
        &core_snapshot,
        modules,
    ))
}
