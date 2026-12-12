use super::args::Opts;
use super::stats::{get_result_signature, Engine, RunResult, RuntimeInfo};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

pub(super) fn discover_runtimes(opts: &Opts, target_vn: &Path) -> Vec<RuntimeInfo> {
    let mut runtimes = Vec::new();

    let varn = |name: &str, bin: &Path, jit_cache: bool| RuntimeInfo {
        engine: Engine::Varn { jit_cache },
        name: name.to_string(),
        bin: bin.to_path_buf(),
        args_prefix: vec!["run".to_string()],
        empty_ext: ".vn",
        empty_body: "print(1)",
    };
    runtimes.push(varn("vn", target_vn, false));
    runtimes.push(varn("vn-cached", target_vn, true));
    if let Some(ref base_path) = opts.baseline {
        runtimes.push(varn("vn-base", base_path, false));
    }

    if let Some(bun_path) = find_binary("bun") {
        runtimes.push(RuntimeInfo {
            engine: Engine::Script,
            name: "bun".to_string(),
            bin: bun_path,
            args_prefix: vec!["run".to_string()],
            empty_ext: ".ts",
            empty_body: "console.log(1)",
        });
    }

    if let Some(node_path) = find_binary("node") {
        runtimes.push(RuntimeInfo {
            engine: Engine::Script,
            name: "node".to_string(),
            bin: node_path,
            args_prefix: vec![],
            empty_ext: ".ts",
            empty_body: "console.log(1)",
        });
    }

    if !opts.skip_python
        && let Some(py_path) = find_binary("python").or_else(|| find_binary("python3"))
    {
        runtimes.push(RuntimeInfo {
            engine: Engine::Python,
            name: "python".to_string(),
            bin: py_path,
            args_prefix: vec![],
            empty_ext: ".py",
            empty_body: "print(1)",
        });
    }

    runtimes
}

pub(super) fn find_binary(cmd: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let Some(candidate) = resolve_in_dir(&dir, cmd) else {
            continue;
        };
        if runs_version(&candidate) {
            return Some(candidate);
        }
        eprintln!(
            "warning: {} does not run `--version`; {cmd} skipped",
            candidate.display()
        );
        return None;
    }
    None
}

#[cfg(windows)]
fn resolve_in_dir(dir: &Path, cmd: &str) -> Option<PathBuf> {
    let exe = dir.join(format!("{cmd}.exe"));
    if exe.is_file() {
        return Some(exe);
    }
    let is_shim = [cmd.to_string(), format!("{cmd}.cmd"), format!("{cmd}.ps1")]
        .iter()
        .any(|name| dir.join(name).is_file());
    if !is_shim {
        return None;
    }
    let real = dir
        .join("node_modules")
        .join(cmd)
        .join("bin")
        .join(format!("{cmd}.exe"));
    real.is_file().then_some(real)
}

#[cfg(not(windows))]
fn resolve_in_dir(dir: &Path, cmd: &str) -> Option<PathBuf> {
    let candidate = dir.join(cmd);
    candidate.is_file().then_some(candidate)
}

fn runs_version(bin: &Path) -> bool {
    Command::new(bin)
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}

pub(super) fn invoke_once(
    rt: &RuntimeInfo,
    file: &Path,
    cache_dir: &Path,
) -> Result<RunResult, Box<dyn std::error::Error>> {
    let mut cmd = Command::new(&rt.bin);
    for arg in &rt.args_prefix {
        cmd.arg(arg);
    }
    cmd.arg(file);
    cmd.env(vn_core::env::EnvVar::CacheDir.name(), cache_dir);
    match rt.engine {
        Engine::Varn { jit_cache } => {
            let mode = if jit_cache { "on" } else { "off" };
            cmd.env(vn_core::env::EnvVar::JitCache.name(), mode);
        }
        Engine::Script => {
            cmd.env("BUN_RUNTIME_TRANSPILER_CACHE_PATH", cache_dir);
        }
        Engine::Python => {}
    }

    let start = Instant::now();
    let output = cmd.output()?;
    let duration = start.elapsed();
    let ms = duration.as_secs_f64() * 1000.0;

    let mut raw = String::from_utf8_lossy(&output.stdout).to_string();
    if !output.stderr.is_empty() {
        if !raw.is_empty() {
            raw.push('\n');
        }
        raw.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    let trimmed = raw.trim();
    let signature = get_result_signature(trimmed);

    Ok(RunResult {
        ms,
        signature,
        output: trimmed.to_string(),
    })
}

pub(super) fn get_cpu_info() -> String {
    const UNKNOWN_CPU: &str = "unknown";
    #[cfg(windows)]
    {
        let out = Command::new("reg")
            .args([
                "query",
                r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0",
                "/v",
                "ProcessorNameString",
            ])
            .output()
            .ok();
        if let Some(o) = out {
            let text = String::from_utf8_lossy(&o.stdout);
            for line in text.lines() {
                if let Some(pos) = line.find("REG_SZ") {
                    let name = line[pos + 6..].trim();
                    if !name.is_empty() {
                        return name.to_string();
                    }
                }
            }
        }
        if let Ok(id) = std::env::var("PROCESSOR_IDENTIFIER") {
            return id;
        }
    }
    UNKNOWN_CPU.to_string()
}

fn first_line_of(bin: &Path, arg: &str) -> String {
    Command::new(bin)
        .arg(arg)
        .output()
        .ok()
        .and_then(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .map(|l| l.trim().to_string())
        })
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

fn git_state(root: &Path) -> String {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let Some(head) = git(&["rev-parse", "--short", "HEAD"]) else {
        return "no git".to_string();
    };
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
        .is_some_and(|status| !status.is_empty());
    if dirty {
        format!("{head}+dirty")
    } else {
        head
    }
}

pub(super) fn provenance(vn: &Path, runtimes: &[RuntimeInfo], root: &Path) -> Vec<String> {
    let mut lines = Vec::new();
    let bytes = std::fs::read(vn).unwrap_or_default();
    lines.push(format!(
        "vn: {} ({} bytes, {:016x})",
        vn.display(),
        bytes.len(),
        vn_core::fingerprint::fingerprint(&bytes)
    ));
    lines.push(format!(
        "source: {}   {}",
        git_state(root),
        first_line_of(vn, "--version")
    ));
    for rt in runtimes {
        if matches!(rt.engine, Engine::Varn { .. }) {
            continue;
        }
        lines.push(format!(
            "{}: {}",
            rt.name,
            first_line_of(&rt.bin, "--version")
        ));
    }
    lines
}
