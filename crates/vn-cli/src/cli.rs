use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use vn_core::env::JitCacheMode;

#[derive(Parser)]
#[command(
    name = "vn",
    version,
    about = "Lenguaje compilado con tipado estático",
    arg_required_else_help = true,
    disable_help_subcommand = false
)]
pub struct Cli {
    /// Biblioteca estandar a usar: una carpeta o `@sealed`
    #[arg(long, global = true, value_name = "DIR")]
    pub std: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

pub fn with_implicit_run(mut args: Vec<String>) -> Vec<String> {
    let known: Vec<String> = Cli::command()
        .get_subcommands()
        .map(|c| c.get_name().to_owned())
        .chain(std::iter::once("help".to_owned()))
        .collect();
    if let Some(first) = args.get(1)
        && !known.contains(first)
        && !first.starts_with('-')
        && looks_like_script(first)
    {
        args.insert(1, "run".to_owned());
    }
    args
}

/// Whether a bare first argument names a script rather than a mistyped
/// subcommand. Anything else is left to clap, which suggests the closest
/// subcommand (`vn tset` -> "a similar subcommand exists: 'test'").
fn looks_like_script(arg: &str) -> bool {
    arg.ends_with(vn_core::file_ext::SOURCE_SUFFIX) || std::path::Path::new(arg).is_file()
}

#[derive(Subcommand)]
pub enum Commands {
    /// Ejecuta un fichero o codigo inline (`-e`)
    Run(RunArgs),

    /// Comprueba tipos sin ejecutar
    Check(CheckArgs),

    /// Abre un REPL
    Repl(ReplArgs),

    /// Mide el tiempo de ejecucion
    Bench(BenchArgs),

    /// Perfila la CPU durante la ejecucion
    Profile(ProfileArgs),

    /// Muestra lo que produce cada fase del compilador
    #[command(subcommand)]
    Inspect(InspectCommands),

    /// Compila a un programa autonomo
    Build(BuildArgs),

    /// Ejecuta las pruebas
    Test(TestArgs),

    /// Ejecuta una tarea declarada en vn.toml
    Task(TaskArgs),

    /// Formatea el codigo
    Fmt(FmtArgs),

    /// Analiza el codigo en busca de problemas
    Lint(LintArgs),

    /// Migra el codigo a la std actual aplicando los reemplazos de @deprecated
    Fix(FixArgs),

    /// Gestiona las dependencias
    #[command(subcommand)]
    Pkg(PkgCommands),

    /// Crea un proyecto nuevo
    Init(InitArgs),

    /// Diagnostica la instalacion
    Doctor,

    /// Gestiona las caches
    #[command(subcommand)]
    Cache(CacheCommands),

    /// Servidor de lenguaje (LSP)
    Lsp(LspArgs),

    /// Adaptador de depuracion (DAP)
    Dap(DapArgs),

    /// Genera completado para la shell
    Completions(CompletionsArgs),

    /// Explica un codigo de error
    Explain(ExplainArgs),

    /// Escribe una copia de vn que lleva dentro su biblioteca estandar
    Seal(SealArgs),

    #[command(hide = true)]
    CompareTiers(CompareTiersArgs),
}

impl Commands {
    pub fn jit_cache(&self, configured: JitCacheMode) -> JitCacheMode {
        if let Self::Bench(BenchArgs {
            jit_cache: false, ..
        })
        | Self::Profile(ProfileArgs {
            jit_cache: false, ..
        }) = self
        {
            JitCacheMode::Off
        } else {
            configured
        }
    }
}

/// De donde sale el codigo: un fichero o `-e`, exactamente uno de los dos.
#[derive(Args)]
#[group(required = true, multiple = false)]
pub struct SourceArgs {
    pub file: Option<String>,

    #[arg(short, long, value_name = "CODE")]
    pub eval: Option<String>,
}

impl SourceArgs {
    /// Nombre de la fuente y, si es inline, su texto.
    pub fn resolve(self) -> (String, Option<String>) {
        match (self.file, self.eval) {
            (_, Some(code)) => (crate::source_name::EVAL.to_owned(), Some(code)),
            (Some(file), None) => (file, None),
            (None, None) => unreachable!("clap exige fichero o --eval"),
        }
    }
}

#[derive(Args)]
pub struct RunArgs {
    #[command(flatten)]
    pub source: SourceArgs,

    #[arg(last = true, value_name = "ARGS")]
    pub script_args: Vec<String>,

    #[arg(short, long)]
    pub verbose: bool,

    #[arg(long)]
    pub trace: bool,

    #[command(flatten)]
    pub permissions: PermissionArgs,
}

#[derive(Args)]
pub struct CompareTiersArgs {
    pub file: String,

    #[arg(last = true, value_name = "ARGS")]
    pub script_args: Vec<String>,
}

#[derive(Args)]
pub struct PermissionArgs {
    #[arg(short = 'A', long = "allow-all")]
    pub allow_all: bool,

    #[arg(long = "allow-read", value_name = "PATHS", num_args = 0..=1, default_missing_value = "*", require_equals = true)]
    pub allow_read: Option<String>,

    #[arg(long = "allow-write", value_name = "PATHS", num_args = 0..=1, default_missing_value = "*", require_equals = true)]
    pub allow_write: Option<String>,

    #[arg(long = "allow-net", value_name = "HOSTS", num_args = 0..=1, default_missing_value = "*", require_equals = true)]
    pub allow_net: Option<String>,

    #[arg(long = "allow-env", value_name = "VARS", num_args = 0..=1, default_missing_value = "*", require_equals = true)]
    pub allow_env: Option<String>,

    #[arg(long = "allow-ffi")]
    pub allow_ffi: bool,

    #[arg(long = "allow-ui")]
    pub allow_ui: bool,

    #[arg(long = "sandbox")]
    pub sandbox: bool,
}

#[derive(Subcommand)]
pub enum InspectCommands {
    /// Imprime la salida de una o mas fases (`-p`)
    Phases(PhasesArgs),

    /// Lista las fases disponibles
    List,

    /// Lista las funciones nativas registradas
    Natives,

    /// Codigo maquina de cada funcion, con su linea de origen
    Machine(ViewArgs),

    /// IR de Cranelift de cada funcion
    Clif(ViewArgs),
}

#[derive(Args)]
pub struct PhasesArgs {
    #[command(flatten)]
    pub permissions: PermissionArgs,

    #[command(flatten)]
    pub source: SourceArgs,

    #[arg(short, long, value_name = "PHASE", default_value = "all")]
    pub phase: String,

    #[arg(long = "fn", value_name = "NAME")]
    pub fn_filter: Option<String>,
}

#[derive(Args)]
pub struct CheckArgs {
    pub files: Vec<String>,

    #[arg(short, long)]
    pub verbose: bool,
}

#[derive(Args)]
pub struct ReplArgs {
    #[command(flatten)]
    pub permissions: PermissionArgs,

    #[arg(long)]
    pub debug_bytecode: bool,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum BenchFormat {
    Text,
    Json,
}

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

#[derive(Args)]
pub struct InitArgs {
    pub dir: Option<String>,

    #[arg(long)]
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    Machine,
    Clif,
}

#[derive(Args)]
pub struct ViewArgs {
    pub file: String,

    #[arg(long, help = "Lee el codigo de stdin; FILE solo le da nombre")]
    pub stdin: bool,

    #[arg(long)]
    pub wrapper: bool,
}

#[derive(Args)]
pub struct ExplainArgs {
    pub code: String,
}

#[derive(Args)]
pub struct CompletionsArgs {
    pub shell: Shell,
}

#[derive(Args)]
pub struct DapArgs {
    /// Direccion host:puerto donde escucha el cliente de depuracion
    #[arg(long)]
    pub connect: String,
}

#[derive(Args, Default)]
pub struct LspArgs {
    #[arg(short, long, help = "Puerto TCP para escuchar en socket (ej: 9257)")]
    pub port: Option<u16>,

    #[arg(
        long,
        help = "Dirección host:puerto TCP para escuchar (ej: 127.0.0.1:9257)"
    )]
    pub tcp: Option<String>,

    #[arg(
        long,
        help = "Servir sobre stdio (por defecto; aceptado por convención)"
    )]
    pub stdio: bool,
}

#[derive(Args)]
pub struct BuildArgs {
    pub file: String,

    #[arg(short, long, value_name = "PATH")]
    pub output: Option<String>,

    #[arg(long, value_name = "TRIPLE")]
    pub platform: Option<String>,

    #[arg(long, value_name = "LEVEL", value_parser = parse_cpu_level)]
    pub cpu: Option<vn_core::cpu_level::CpuLevel>,

    #[arg(short, long)]
    pub verbose: bool,

    #[command(flatten)]
    pub permissions: PermissionArgs,
}

fn parse_cpu_level(text: &str) -> Result<vn_core::cpu_level::CpuLevel, String> {
    vn_core::cpu_level::CpuLevel::of(text).ok_or_else(|| {
        let names: Vec<&str> = vn_core::cpu_level::CpuLevel::ALL
            .iter()
            .map(|level| level.name())
            .collect();
        format!(
            "unknown cpu level `{text}`; expected one of {}",
            names.join(", ")
        )
    })
}

#[derive(Args)]
pub struct AddArgs {
    pub alias: String,

    pub origin: String,
}

#[derive(Args)]
pub struct RemoveArgs {
    pub alias: String,
}

#[derive(Subcommand)]
pub enum PkgCommands {
    Add(AddArgs),

    Remove(RemoveArgs),

    Install,

    Update,

    Tree,

    /// Verifica la integridad de vn.lock
    Verify,
}

#[derive(Subcommand)]
pub enum CacheCommands {
    Clean,
}

#[derive(ValueEnum, Clone, Debug)]
#[allow(clippy::enum_variant_names)]
pub enum Shell {
    Bash,
    Zsh,
    Fish,
    PowerShell,
    Elvish,
}

#[derive(Args)]
pub struct TestArgs {
    #[command(flatten)]
    pub permissions: PermissionArgs,

    #[arg(
        value_name = "PATH",
        help = "Fichero, directorio o patron glob (p. ej. \"tests/*jit*.vn\")"
    )]
    pub path: Option<String>,

    #[arg(short, long)]
    pub filter: Option<String>,

    #[arg(
        short = 'j',
        long,
        value_name = "N",
        help = "Workers en paralelo (por defecto: todos los cores)"
    )]
    pub jobs: Option<usize>,

    #[arg(long)]
    pub fail_fast: bool,

    #[arg(short, long)]
    pub verbose: bool,
}

#[derive(Args)]
pub struct TaskArgs {
    pub name: Option<String>,

    #[arg(last = true, value_name = "ARGS")]
    pub args: Vec<String>,
}

#[derive(Args)]
pub struct FmtArgs {
    pub paths: Vec<String>,

    #[arg(long)]
    pub check: bool,

    #[arg(long)]
    pub stdin: bool,

    #[arg(long, value_name = "PATH")]
    pub stdin_filename: Option<String>,

    #[arg(short, long)]
    pub verbose: bool,
}

#[derive(Args)]
pub struct LintArgs {
    pub paths: Vec<String>,

    #[arg(long)]
    pub fix: bool,

    #[arg(long)]
    pub deny_warnings: bool,
}

#[derive(Args)]
pub struct FixArgs {
    pub paths: Vec<String>,

    /// No escribe nada; sale con error si algun archivo cambiaria
    #[arg(long)]
    pub check: bool,
}

#[derive(Args)]
pub struct SealArgs {
    /// Ejecutable sellado a escribir
    #[arg(long, value_name = "EXE")]
    pub out: std::path::PathBuf,
}
