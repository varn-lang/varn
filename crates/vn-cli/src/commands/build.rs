use crate::cli::{BuildArgs, Target};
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

    let out_path = resolve_output_path(&args.file, args.output.as_deref(), args.target.extension());

    match args.target {
        Target::Bytecode => {
            vn_pipeline::portable::write_portable(&out_path, &compiled.graph_artifact)?
        }
        Target::Exe => build_exe(
            session,
            &compiled,
            &args.permissions,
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
        args.target.label()
    ));
    Ok(())
}

fn build_exe(
    session: &vn_pipeline::Session,
    compiled: &vn_pipeline::Executable,
    permissions: &crate::cli::PermissionArgs,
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
    let bundle = vn_aot::build_bundle(
        &compiled.graph_artifact,
        &loader,
        crate::policy::embedded_capabilities(permissions),
    )
    .map_err(CliError::fatal)?;
    let stub = vn_aot::choose_stub(&bundle.required_native_modules).map_err(CliError::fatal)?;
    let stub_path = stub_path(stub)?;
    vn_aot_rt::write_executable(&stub_path, Path::new(out_path), &bundle)
        .map_err(CliError::fatal)?;
    if verbose {
        terminal::tagged(
            "AOT",
            format!(
                "{} images, runtime '{stub}', natives: {}",
                bundle.images.len(),
                bundle.required_native_modules.join(", ")
            ),
        );
    }
    Ok(())
}

fn stub_path(stub: &str) -> Result<PathBuf, CliError> {
    let file = if cfg!(windows) {
        format!("{stub}.exe")
    } else {
        stub.to_owned()
    };
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&file)))
        .filter(|path| path.exists())
        .ok_or_else(|| {
            CliError::fatal(format!(
                "cannot find '{file}' next to vn. Build the workspace to produce the runtimes."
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
