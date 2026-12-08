use std::sync::Arc;

use vn_modules::library::{Distribution, Library};
use vn_modules::project::Project;
use vn_pipeline::Session;

use crate::cli::Commands;
use crate::error::CliError;

pub fn session(command: &Commands, std: Option<&str>, project: Project) -> Arc<Session> {
    vn_modules::project::apply_env(&project);
    crate::code_store::register();
    let library = match command {
        Commands::StdBundle(_) => Library::without_std(vn_builtins::natives()),
        Commands::Run(_)
        | Commands::Check(_)
        | Commands::Repl(_)
        | Commands::Bench(_)
        | Commands::Profile(_)
        | Commands::Inspect(_)
        | Commands::Build(_)
        | Commands::Test(_)
        | Commands::Task(_)
        | Commands::Fmt(_)
        | Commands::Lint(_)
        | Commands::Pkg(_)
        | Commands::Init(_)
        | Commands::Doctor
        | Commands::Cache(_)
        | Commands::Lsp(_)
        | Commands::Dap(_)
        | Commands::Completions(_)
        | Commands::Explain(_)
        | Commands::CompareTiers(_) => crate::std_source::load(std, &project),
    };
    let distribution = Distribution {
        toolchain: vn_toolchain::TOOLCHAIN,
        library: Arc::new(library),
    };
    Arc::new(Session::of(distribution, project))
}

pub fn require_std(command: &Commands, session: &Session) -> Result<(), CliError> {
    match command {
        Commands::Run(_)
        | Commands::Check(_)
        | Commands::Repl(_)
        | Commands::Bench(_)
        | Commands::Profile(_)
        | Commands::Inspect(_)
        | Commands::Build(_)
        | Commands::Test(_)
        | Commands::Task(_)
        | Commands::Lint(_)
        | Commands::Dap(_)
        | Commands::CompareTiers(_) => match session.distribution().library.load_error() {
            Some(reason) => Err(CliError::fatal(reason)),
            None => Ok(()),
        },
        Commands::Fmt(_)
        | Commands::Pkg(_)
        | Commands::Init(_)
        | Commands::Doctor
        | Commands::Cache(_)
        | Commands::Lsp(_)
        | Commands::Completions(_)
        | Commands::Explain(_)
        | Commands::StdBundle(_) => Ok(()),
    }
}
