use crate::cli::{BuildArgs, Emit};
use crate::error::CliError;
use vn_core::term::terminal;

use std::path::{Path, PathBuf};

pub fn execute(session: &vn_pipeline::Session, args: BuildArgs) -> Result<(), CliError> {
    let source = vn_pipeline::Source::file(&args.file)?;

    let compiled = crate::exec::compile(
        session,
        source,
        vn_pipeline::CachePolicy::Bypass,
        &Default::default(),
        args.verbose,
    )?;

    let platform = args
        .platform
        .as_deref()
        .map_or_else(vn_aot_rt::Platform::host, vn_aot_rt::Platform::parse);
    let extension = match args.emit {
        Emit::Bytecode => vn_core::file_ext::COMPILED.to_owned(),
        Emit::Program => platform.program_suffix().trim_start_matches('.').to_owned(),
    };
    let out_path = resolve_output_path(&args.file, args.output.as_deref(), &extension);

    match args.emit {
        Emit::Bytecode => {
            vn_pipeline::portable::write_portable(&out_path, &compiled.graph_artifact)?
        }
        Emit::Program => build_program(
            session,
            &compiled,
            &args.permissions,
            args.platform.as_deref(),
            &out_path,
            args.verbose,
        )?,
    }

    let size = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);

    terminal::log(format!(
        "Built '{}' → '{}' ({} KB, target: {})",
        args.file,
        out_path,
        size / 1024,
        args.emit.label()
    ));
    if !compiled.graph_artifact.required_capabilities.is_empty() {
        terminal::tagged(
            "Varn",
            format_args!(
                "requires {}",
                compiled.graph_artifact.required_capabilities.join(", ")
            ),
        );
    }
    Ok(())
}

fn build_program(
    session: &vn_pipeline::Session,
    compiled: &vn_pipeline::Executable,
    permissions: &crate::cli::PermissionArgs,
    triple: Option<&str>,
    out_path: &str,
    verbose: bool,
) -> Result<(), CliError> {
    let loader = vn_runtime::PipelineLoader::new(session.shared_resolver());
    if verbose {
        terminal::tagged(
            "AOT",
            "compiling every reachable function to machine code...",
        );
    }
    let (bundle, stats) = vn_aot::build_bundle(
        &compiled.graph_artifact,
        &loader,
        crate::policy::embedded_capabilities(permissions),
        triple,
    )
    .map_err(CliError::fatal)?;
    let stub = vn_aot::choose_stub(&bundle.required_native_modules).map_err(CliError::fatal)?;
    let platform = triple.map_or_else(vn_aot_rt::Platform::host, vn_aot_rt::Platform::parse);
    let runtime_path = runtime_path(stub, &platform)?;
    vn_aot_rt::Carrier::attach(
        &vn_aot_rt::APPENDED_TRAILER,
        &runtime_path,
        Path::new(out_path),
        &bundle,
    )
    .map_err(CliError::fatal)?;
    if verbose {
        report_largest(&stats);
        terminal::tagged(
            "AOT",
            format!(
                "{} images ({} KB machine code), {} modules ({} KB bytecode), runtime '{stub}', natives: {}",
                bundle.images.len(),
                bundle
                    .images
                    .iter()
                    .map(|(_, image)| image.code_len())
                    .sum::<usize>()
                    / 1024,
                bundle.modules.len(),
                bundle
                    .modules
                    .values()
                    .map(|proto| postcard::to_allocvec(proto).map_or(0, |bytes| bytes.len()))
                    .sum::<usize>()
                    / 1024,
                bundle.required_native_modules.join(", ")
            ),
        );
    }
    Ok(())
}

fn runtime_path(stub: &str, platform: &vn_aot_rt::Platform) -> Result<PathBuf, CliError> {
    let name = if platform.is_host() {
        stub.to_owned()
    } else {
        format!("{stub}-{}", platform.label())
    };
    let file = format!("{name}{}", platform.program_suffix());
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&file)))
        .filter(|path| path.exists())
        .ok_or_else(|| {
            CliError::fatal(format!(
                "cannot find the runtime '{file}' next to vn for {}. Build it for that platform and place it beside vn.",
                platform.label()
            ))
        })
}

fn resolve_output_path(source_file: &str, output: Option<&str>, default_ext: &str) -> String {
    let src = Path::new(source_file);
    let stem = src.file_stem().unwrap_or_default().to_string_lossy();

    match output {
        Some(out) => {
            let out_path = Path::new(out);
            if out_path.is_dir() || out.ends_with('/') || out.ends_with('\\') {
                let filename = if default_ext.is_empty() {
                    stem.to_string()
                } else {
                    format!("{stem}.{default_ext}")
                };
                out_path.join(filename).to_string_lossy().into_owned()
            } else {
                out.to_owned()
            }
        }
        None => {
            if default_ext.is_empty() {
                stem.to_string()
            } else {
                src.with_extension(default_ext)
                    .to_string_lossy()
                    .into_owned()
            }
        }
    }
}

fn report_largest(stats: &[vn_aot::ImageStat]) {
    let resume: usize = stats
        .iter()
        .filter(|s| s.resume)
        .map(|s| s.code_bytes)
        .sum();
    terminal::tagged(
        "AOT",
        format!(
            "{} KB of the machine code belongs to async/generator resume entries",
            resume / 1024
        ),
    );
    let mut by_module: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for stat in stats {
        *by_module.entry(stat.module.as_str()).or_default() += stat.code_bytes;
    }
    let mut ranked: Vec<_> = by_module.into_iter().collect();
    ranked.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
    for (module, bytes) in ranked.into_iter().take(8) {
        terminal::tagged("AOT", format!("  {module}: {} KB", bytes / 1024));
    }
}
