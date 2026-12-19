use crate::cli::{InspectCommands, PhasesArgs, ViewKind};
use crate::error::CliError;

pub fn execute(session: &vn_pipeline::Session, cmd: InspectCommands) -> Result<(), CliError> {
    match cmd {
        InspectCommands::Phases(args) => phases(session, args),
        InspectCommands::List => {
            vn_debug::print_phases();
            Ok(())
        }
        InspectCommands::Natives => {
            crate::debug_print::natives(&session.distribution().library);
            Ok(())
        }
        InspectCommands::Machine(args) => super::view::execute(session, ViewKind::Machine, args),
        InspectCommands::Clif(args) => super::view::execute(session, ViewKind::Clif, args),
        InspectCommands::Mir(args) => super::view::execute(session, ViewKind::Mir, args),
    }
}

fn phases(session: &vn_pipeline::Session, args: PhasesArgs) -> Result<(), CliError> {
    let mut debug = parse_debug_opt(&args.phase)?;
    debug.fn_filter = args.fn_filter;
    let (file_path, eval) = args.source.resolve();

    crate::inspect::run_for(session, &file_path, eval.as_deref(), &debug);

    let executable = match eval {
        Some(code) => crate::exec::compile(
            session,
            vn_pipeline::Source::virtual_source(&file_path, &code),
            vn_pipeline::CachePolicy::Bypass,
            &debug,
            false,
        )?,
        None => crate::exec::load(session, &file_path, &debug, false)?,
    };
    if debug.needs_execution() {
        crate::exec::run(
            session,
            executable,
            crate::exec::policy(&args.permissions, &debug, false),
        )?;
    }
    Ok(())
}

fn parse_debug_opt(spec: &str) -> Result<vn_pipeline::DebugFlags, CliError> {
    vn_debug::flags::parse_debug_flags(spec).map_err(|e| CliError::usage(e.message))
}
