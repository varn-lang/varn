use crate::error::CliError;

type CliResult<T> = Result<T, CliError>;

pub fn run_doctor(library: &vn_modules::library::Library) -> CliResult<()> {
    println!("Varn Doctor");
    println!("  version: {}", env!("CARGO_PKG_VERSION"));
    match std::env::current_exe() {
        Ok(exe_path) => println!("  exe: {}", exe_path.display()),
        Err(_) => println!("  exe: <unavailable>"),
    }

    println!(
        "  {}: {}",
        vn_core::env::EnvVar::Home.name(),
        vn_core::paths::vn_home_dir().display()
    );
    println!("  cache dir: {}", vn_core::paths::vn_cache_dir().display());
    match &vn_core::env::process().std {
        Some(raw) => println!("  VN_STD: {raw}"),
        None => println!("  VN_STD: <not set>"),
    }

    println!(
        "  edition: newest {}, oldest supported {}",
        vn_core::Edition::CURRENT,
        vn_core::Edition::OLDEST
    );
    if let Ok(project) = vn_modules::project::Project::discover(vn_modules::project::Anchor::Cwd)
        && project.manifest_path.is_some()
    {
        println!("  project edition: {}", project.manifest.edition());
    }

    match library.description() {
        Some((desc, prov)) => {
            let origin = match prov {
                vn_modules::std_root::StdProvenance::Flag => "--std",
                vn_modules::std_root::StdProvenance::Env => "VN_STD",
                vn_modules::std_root::StdProvenance::Manifest => "vn.toml",
                vn_modules::std_root::StdProvenance::Sealed => "sealed into this binary",
                vn_modules::std_root::StdProvenance::BuildTree => "the tree this vn was built from",
            };
            println!("  std: {desc} (via {origin})");
        }
        None => println!("  std: none resolved"),
    }

    println!("  environment:");
    for var in vn_core::env::EnvVar::ALL {
        let shown = match vn_core::env::raw(*var) {
            Some(value) => format!("= {value}"),
            None => "(unset)".to_owned(),
        };
        println!("    {:<24} {:<10} {}", var.name(), shown, var.doc());
    }
    for name in vn_core::env::unknown_vars() {
        println!("    {name}: unknown VN_ variable (typo?)");
    }

    match library.load_error() {
        Some(reason) => {
            println!("  status: BROKEN");
            Err(CliError::fatal(reason))
        }
        None => {
            println!("  status: ok");
            Ok(())
        }
    }
}
