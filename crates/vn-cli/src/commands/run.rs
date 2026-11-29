use crate::{cli::RunArgs, error::CliError};

pub fn execute(session: &vn_pipeline::Session, args: RunArgs) -> Result<(), CliError> {
    let (file_path, eval) = args.source.resolve();

    let debug = vn_pipeline::DebugFlags {
        trace: args.trace,
        ..Default::default()
    };

    let executable = match eval {
        Some(code) => crate::exec::compile(
            session,
            vn_pipeline::Source::virtual_source(&file_path, &code),
            vn_pipeline::CachePolicy::Bypass,
            &debug,
            args.verbose,
        )?,
        None => crate::exec::load(session, &file_path, &debug, args.verbose)?,
    };
    crate::exec::run(
        session,
        executable,
        crate::exec::policy(&args.permissions, &debug, false),
    )
}
