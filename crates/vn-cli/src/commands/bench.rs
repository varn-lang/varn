use crate::bench::{run_bench, BenchOpts, Format, ProfileOpts};
use crate::{
    cli::{BenchArgs, BenchFormat, ProfileArgs},
    error::CliError,
};

fn check_runs(runs: usize) -> Result<(), CliError> {
    if runs == 0 {
        return Err(CliError::usage("--runs must be at least 1"));
    }
    Ok(())
}

pub fn execute(session: &vn_pipeline::Session, args: BenchArgs) -> Result<(), CliError> {
    check_runs(args.runs)?;
    let (file_path, eval) = args.source.resolve();
    run_bench(
        session,
        &file_path,
        eval.as_deref(),
        &BenchOpts {
            runs: args.runs,
            warmup: args.warmup,
            show_output: args.show_output,
            verbose: args.verbose,
            format: match args.format {
                BenchFormat::Text => Format::Text,
                BenchFormat::Json => Format::Json,
            },
            baseline: args.baseline,
            max_regression: args.max_regression,
            profile: None,
            min_clif_coverage: None,
            capabilities: crate::policy::capabilities(&args.permissions),
        },
    )
}

pub fn profile(session: &vn_pipeline::Session, args: ProfileArgs) -> Result<(), CliError> {
    check_runs(args.runs)?;
    if args.hz == 0 {
        return Err(CliError::usage("--hz must be at least 1"));
    }
    let (file_path, eval) = args.source.resolve();
    run_bench(
        session,
        &file_path,
        eval.as_deref(),
        &BenchOpts {
            runs: args.runs,
            warmup: args.warmup,
            show_output: false,
            verbose: args.verbose,
            format: Format::Text,
            baseline: None,
            max_regression: None,
            profile: Some(ProfileOpts {
                hz: args.hz,
                out: args.out,
            }),
            min_clif_coverage: args.min_clif_coverage,
            capabilities: crate::policy::capabilities(&args.permissions),
        },
    )
}
