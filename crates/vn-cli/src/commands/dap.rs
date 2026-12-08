use crate::cli::DapArgs;
use crate::error::CliError;
use vn_modules::library::Distribution;

pub fn execute(distribution: Distribution, args: DapArgs) -> Result<(), CliError> {
    vn_dap::adapter::run(distribution, &args.connect)
        .map_err(|e| CliError::fatal(format!("dap: cannot connect to {}: {e}", args.connect)))
}
