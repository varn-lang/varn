use crate::cli::Commands;
use crate::error::CliError;

pub fn init(project: &vn_modules::project::Project) {
    vn_modules::project::apply_env(project);
    vn_modules::std_root::pin_project(project);
    crate::std_source::register();
    crate::code_store::register();
    vn_builtins::register_provider();
}

pub fn require_std(command: &Commands) -> Result<(), CliError> {
    if matches!(command, Commands::Lsp(_) | Commands::Doctor) {
        return Ok(());
    }
    match vn_builtins::std_load_error() {
        Some(reason) => Err(CliError::fatal(reason)),
        None => Ok(()),
    }
}
