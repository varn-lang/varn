use crate::cli::{Commands, InspectCommands, SourceArgs};
use crate::commands;
use crate::error::CliError;
use std::path::Path;
use std::sync::Arc;
use vn_modules::project::Project;
use vn_pipeline::{Anchor, Session};

fn source_anchor(source: &SourceArgs) -> Anchor<'_> {
    match (source.file.as_deref(), source.eval.as_deref()) {
        (_, Some(_)) | (None, None) => Anchor::Cwd,
        (Some(file), None) => Anchor::File(Path::new(file)),
    }
}

fn path_anchor(path: Option<&str>) -> Anchor<'_> {
    match path.map(Path::new) {
        Some(path) if path.is_dir() => Anchor::Dir(path),
        Some(path) => Anchor::File(path),
        None => Anchor::Cwd,
    }
}

fn anchor_of(cmd: &Commands) -> Option<Anchor<'_>> {
    match cmd {
        Commands::Run(args) => Some(source_anchor(&args.source)),
        Commands::Bench(args) => Some(source_anchor(&args.source)),
        Commands::Profile(args) => Some(source_anchor(&args.source)),
        Commands::Inspect(InspectCommands::Phases(args)) => Some(source_anchor(&args.source)),
        Commands::Inspect(
            InspectCommands::Machine(args)
            | InspectCommands::Clif(args)
            | InspectCommands::Mir(args),
        ) => Some(path_anchor(Some(&args.file))),
        Commands::Inspect(InspectCommands::List | InspectCommands::Natives) => Some(Anchor::Cwd),
        Commands::CompareTiers(args) => Some(path_anchor(Some(&args.file))),
        Commands::Build(args) => Some(path_anchor(Some(&args.file))),
        Commands::Check(args) => Some(path_anchor(args.files.first().map(String::as_str))),
        Commands::Test(args) => Some(path_anchor(args.path.as_deref())),
        Commands::Fmt(args) => Some(path_anchor(
            args.stdin_filename
                .as_deref()
                .or_else(|| args.paths.first().map(String::as_str)),
        )),
        Commands::Lint(args) => Some(path_anchor(args.paths.first().map(String::as_str))),
        Commands::Fix(args) => Some(path_anchor(args.paths.first().map(String::as_str))),
        Commands::Repl(_)
        | Commands::Task(_)
        | Commands::Pkg(_)
        | Commands::Doctor
        | Commands::Lsp(_)
        | Commands::Dap(_)
        | Commands::Seal(_) => Some(Anchor::Cwd),
        Commands::Init(_)
        | Commands::Cache(_)
        | Commands::Completions(_)
        | Commands::Explain(_) => None,
    }
}

pub fn project_for(cmd: &Commands) -> Result<Project, CliError> {
    match anchor_of(cmd) {
        Some(anchor) => Project::discover(anchor).map_err(CliError::from),
        None => Ok(Project::detached()),
    }
}

pub fn run(cmd: Commands, session: &Arc<Session>) -> Result<(), CliError> {
    match cmd {
        Commands::Run(args) => commands::run::execute(session, args),
        Commands::Check(args) => commands::check::execute(session, args),
        Commands::Repl(args) => commands::repl::execute(session, args),
        Commands::Bench(args) => commands::bench::execute(session, args),
        Commands::Profile(args) => commands::bench::profile(session, args),
        Commands::Inspect(sub) => commands::inspect::execute(session, sub),
        Commands::CompareTiers(args) => {
            commands::compare_tiers::execute(&args.file, &args.script_args)
        }
        Commands::Build(args) => commands::build::execute(session, args),
        Commands::Test(args) => commands::test::execute(Arc::clone(session), args),
        Commands::Task(args) => commands::task::execute(session, args),
        Commands::Fmt(args) => commands::fmt::execute(session, args),
        Commands::Lint(args) => commands::lint::execute(session, args),
        Commands::Fix(args) => commands::fix::execute(session, args),
        Commands::Doctor => commands::doctor::execute(session),
        Commands::Cache(sub) => commands::cache::execute(sub),
        Commands::Lsp(args) => commands::lsp::execute(session.distribution().clone(), args),
        Commands::Init(args) => commands::init::execute(args),
        Commands::Completions(args) => commands::completions::execute(args),
        Commands::Explain(args) => commands::explain::execute(args),
        Commands::Dap(args) => commands::dap::execute(session.distribution().clone(), args),
        Commands::Pkg(sub) => {
            let project = vn_modules::project::Project::owning(vn_modules::project::Anchor::Cwd)?;
            commands::pkg::execute(session, &project, sub)
        }
        Commands::Seal(args) => commands::seal::execute(session, args),
    }
}
