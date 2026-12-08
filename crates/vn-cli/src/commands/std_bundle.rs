use std::sync::Arc;

use vn_modules::library::{Distribution, Library};
use vn_modules::std_root::StdProvenance;
use vn_pipeline::Session;

use crate::cli::StdBundleArgs;
use crate::error::CliError;

pub fn execute(session: &Session, args: StdBundleArgs) -> Result<(), CliError> {
    let std_dir = std::path::PathBuf::from(&args.std_dir);
    let out = std::path::PathBuf::from(&args.out);
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| CliError::fatal(format!("cannot create '{}': {e}", parent.display())))?;
    }
    let library =
        Library::from_sources(vn_builtins::natives(), std_dir.clone(), StdProvenance::Env);
    let building = Session::of(
        Distribution {
            library: Arc::new(library),
            ..session.distribution().clone()
        },
        session.project().clone(),
    );
    let bytes = vn_pipeline::stdlib_image::compile_stdlib_image(&std_dir, building.resolver())
        .map_err(CliError::fatal)?;
    std::fs::write(&out, &bytes)
        .map_err(|e| CliError::fatal(format!("cannot write '{}': {e}", out.display())))?;
    eprintln!("wrote {} ({} bytes)", out.display(), bytes.len());
    Ok(())
}
