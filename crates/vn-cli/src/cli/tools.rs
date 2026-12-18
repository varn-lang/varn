use super::*;

#[derive(Args)]
pub struct BenchArgs {
    #[command(flatten)]
    pub permissions: PermissionArgs,

    #[command(flatten)]
    pub source: SourceArgs,

    #[arg(long, default_value = "10", value_name = "N")]
    pub runs: usize,

    #[arg(long, default_value = "1", value_name = "N")]
    pub warmup: usize,

    #[arg(long)]
    pub show_output: bool,

    #[arg(short, long)]
    pub verbose: bool,

    #[arg(long, value_enum, default_value = "text")]
    pub format: BenchFormat,

    #[arg(long, value_name = "FILE")]
    pub baseline: Option<String>,

    #[arg(long, value_name = "PCT", requires = "baseline")]
    pub max_regression: Option<f64>,

    /// Reutiliza el codigo maquina persistido en vez de compilar en cada medida
    #[arg(long)]
    pub jit_cache: bool,
}

#[derive(Args)]
pub struct ProfileArgs {
    #[command(flatten)]
    pub permissions: PermissionArgs,

    #[command(flatten)]
    pub source: SourceArgs,

    #[arg(long, default_value = "10", value_name = "N")]
    pub runs: usize,

    #[arg(long, default_value = "1", value_name = "N")]
    pub warmup: usize,

    #[arg(long, default_value = "1000", value_name = "HZ")]
    pub hz: u32,

    #[arg(
        short,
        long,
        value_name = "FILE",
        help = "Escribe las pilas plegadas (flame graph)"
    )]
    pub out: Option<String>,

    #[arg(long, value_name = "PCT")]
    pub min_clif_coverage: Option<f64>,

    /// Reutiliza el codigo maquina persistido en vez de compilar en cada medida
    #[arg(long)]
    pub jit_cache: bool,

    #[arg(short, long)]
    pub verbose: bool,
}
