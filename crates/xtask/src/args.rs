use std::path::PathBuf;

#[derive(Debug, Clone)]
pub(super) struct Opts {
    pub(super) runs: usize,
    pub(super) warmup: usize,
    pub(super) only: Option<Vec<String>>,
    pub(super) baseline: Option<PathBuf>,
    pub(super) bin: Option<PathBuf>,
    pub(super) skip_python: bool,
    pub(super) compact: bool,
    pub(super) markdown: bool,
    pub(super) json: bool,
    pub(super) detailed: bool,
    pub(super) no_color: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            runs: 21,
            warmup: 3,
            only: None,
            baseline: None,
            bin: None,
            skip_python: false,
            compact: false,
            markdown: false,
            json: false,
            detailed: false,
            no_color: false,
        }
    }
}

pub(super) fn parse_args() -> Result<Opts, String> {
    let mut opts = Opts::default();
    let mut args = std::env::args().skip(1);

    if let Some(first) = args.next()
        && first != "compare"
        && first != "bench"
    {
        if first == "--help" || first == "-h" {
            print_help();
            std::process::exit(0);
        }
        if first.starts_with('-') {
            parse_option(&mut opts, &first, &mut args)?;
        } else {
            return Err(format!(
                "Unknown command: '{first}'. Usage: cargo run -p xtask -- compare [options]"
            ));
        }
    }

    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            print_help();
            std::process::exit(0);
        }
        parse_option(&mut opts, &arg, &mut args)?;
    }

    if opts.runs < 3 {
        return Err("--runs must be at least 3 (two are warmup)".into());
    }
    if opts.warmup >= opts.runs {
        return Err("--warmup must be less than --runs".into());
    }

    Ok(opts)
}

fn parse_option(
    opts: &mut Opts,
    flag: &str,
    args: &mut impl Iterator<Item = String>,
) -> Result<(), String> {
    match flag {
        "--runs" | "-r" => {
            let val = args
                .next()
                .ok_or_else(|| "--runs requires an integer value".to_string())?;
            opts.runs = val
                .parse::<usize>()
                .map_err(|_| format!("Invalid runs value: '{val}'"))?;
        }
        "--warmup" | "-w" => {
            let val = args
                .next()
                .ok_or_else(|| "--warmup requires an integer value".to_string())?;
            opts.warmup = val
                .parse::<usize>()
                .map_err(|_| format!("Invalid warmup value: '{val}'"))?;
        }
        "--only" | "-o" => {
            let val = args.next().ok_or_else(|| {
                "--only requires a benchmark name or comma-separated list".to_string()
            })?;
            let items: Vec<String> = val
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if let Some(ref mut existing) = opts.only {
                existing.extend(items);
            } else {
                opts.only = Some(items);
            }
        }
        "--baseline" | "-b" => {
            let val = args
                .next()
                .ok_or_else(|| "--baseline requires a path to vn binary".to_string())?;
            let path = PathBuf::from(&val);
            if !path.exists() {
                return Err(format!("Baseline binary not found at: {}", path.display()));
            }
            opts.baseline = Some(path);
        }
        "--bin" => {
            let val = args
                .next()
                .ok_or_else(|| "--bin requires a path to the vn binary to measure".to_string())?;
            let path = PathBuf::from(&val);
            if !path.exists() {
                return Err(format!("Binary not found at: {}", path.display()));
            }
            opts.bin = Some(path);
        }
        "--skip-python" | "-sp" => {
            opts.skip_python = true;
        }
        "--compact" | "-c" => {
            opts.compact = true;
        }
        "--markdown" | "-m" => {
            opts.markdown = true;
        }
        "--json" | "-j" => {
            opts.json = true;
        }
        "--detailed" | "-d" => {
            opts.detailed = true;
        }
        "--no-color" => {
            opts.no_color = true;
        }
        other => {
            return Err(format!(
                "Unknown option: '{other}'. Use --help to see available flags."
            ));
        }
    }
    Ok(())
}

pub(super) fn print_help() {
    println!(
        r#"cargo run -p xtask -- compare — High-precision runtime benchmark comparison harness
cargo run -p xtask -- std-scaffold <mod> [--class Name] [--dry-run] — New stdlib module scaffold

USAGE:
    cargo run -p xtask -- compare [OPTIONS]
    cargo run -p xtask -- bench [OPTIONS]

`vn` compiles on every run, as bun and node do; `vn-cached` reuses the machine
code persisted by an earlier run. The order of the runtimes rotates every iteration, each iteration
is a paired sample, and a verdict needs the 99% bootstrap interval of the
paired median ratio to exclude 1 and the ratio to pass 5%. `vn` and `vn-cached`
are judged separately.

OPTIONS:
    -r, --runs <N>         Total runs per benchmark per runtime (default: 21, min: 3)
    -w, --warmup <N>       Warmup runs discarded before sampling (default: 3)
    -o, --only <NAMES>     Comma-separated list of benchmarks to run (e.g. fib,matrix,str_ops)
    -b, --baseline <PATH>  Path to baseline vn executable to compare against as 'vn-base'
        --bin <PATH>       vn executable to measure instead of target/release/vn (use the
                           sealed dist binary to measure what is shipped)
    -sp, --skip-python     Skip Python execution even if installed
    -c, --compact          Compact visual table with relative progress bars
    -m, --markdown         Print results as a Markdown table
    -j, --json             Output detailed results as JSON
    -d, --detailed         Include extended statistics (mean, stddev, P95)
        --no-color         Disable ANSI color output
    -h, --help             Show this help message
"#
    );
}
