use crate::cli::DapArgs;
use crate::error::CliError;

pub fn execute(args: DapArgs) -> Result<(), CliError> {
    vn_dap::adapter::run(&args.connect)
        .map_err(|e| CliError::fatal(format!("dap: cannot connect to {}: {e}", args.connect)))
}
