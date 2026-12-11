use super::args::Opts;
use super::benches::BenchDef;
use super::run::invoke_once;
use super::stats::{paired_comparison, seed_of, Engine, RowResult, RuntimeInfo, SampleStats};
use super::term::Term;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const UNSTABLE_STARTUP: f64 = 0.10;

pub(super) struct Startup {
    pub(super) probes: HashMap<String, PathBuf>,
    pub(super) stats: HashMap<String, SampleStats>,
}

pub(super) fn calibrate_runtimes(
    term: &Term,
    opts: &Opts,
    runtimes: &[RuntimeInfo],
    temp_root: &Path,
    cache_dirs: &HashMap<String, PathBuf>,
) -> Result<Startup, Box<dyn std::error::Error>> {
    let startup_dir = temp_root.join("startup");
    std::fs::create_dir_all(&startup_dir)?;

    let mut startup_files = HashMap::new();
    for rt in runtimes {
        let probe = startup_dir.join(format!("startup_{}{}", rt.name, rt.empty_ext));
        std::fs::write(&probe, rt.empty_body)?;
        startup_files.insert(rt.name.clone(), probe);
    }

    let mut startup_samples: HashMap<String, Vec<f64>> = HashMap::new();
    for rt in runtimes {
        startup_samples.insert(rt.name.clone(), Vec::with_capacity(opts.runs));
    }

    for i in 0..opts.runs {
        for k in 0..runtimes.len() {
            let rt = &runtimes[(i + k) % runtimes.len()];
            let file = &startup_files[&rt.name];
            let cdir = &cache_dirs[&rt.name];
            let res = invoke_once(rt, file, cdir)?;
            if i >= opts.warmup {
                startup_samples.get_mut(&rt.name).unwrap().push(res.ms);
            }
        }
    }

    let mut startup_stats: HashMap<String, SampleStats> = HashMap::new();
    for rt in runtimes {
        let stats = SampleStats::compute(&startup_samples[&rt.name]);
        startup_stats.insert(rt.name.clone(), stats);
    }

    if !opts.json {
        let unstable: Vec<String> = runtimes
            .iter()
            .filter(|rt| {
                let st = &startup_stats[&rt.name];
                st.median > 0.0 && (st.p75 - st.p25) / st.median > UNSTABLE_STARTUP
            })
            .map(|rt| rt.name.clone())
            .collect();
        if !unstable.is_empty() {
            println!(
                "  {}",
                term.yellow(&format!(
                    "⚠ unstable machine: startup spread (interquartile) exceeds {:.0}% of the median for {}; \
                     verdicts stay valid (paired intervals) but widen",
                    UNSTABLE_STARTUP * 100.0,
                    unstable.join(", ")
                ))
            );
        }
        println!(
            "  {}",
            term.bold_cyan("🚀 Startup Latency (empty program):")
        );
        let max_su = startup_stats
            .values()
            .map(|s| s.median)
            .fold(0.0f64, f64::max);

        for rt in runtimes {
            let st = &startup_stats[&rt.name];
            let bar_len = if max_su > 0.0 {
                ((st.median / max_su) * 26.0).round() as usize
            } else {
                1
            }
            .max(1);
            let bar_str = term.bar(&rt.name, bar_len);
            let extra = if rt.name == "vn" {
                if let Some(bun_st) = startup_stats.get("bun") {
                    let factor = bun_st.median / st.median.max(0.1);
                    format!(
                        "   {}",
                        term.bold_green(&format!("[⚡ {:.1}x faster]", factor))
                    )
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            let rt_pad = 7_usize.saturating_sub(rt.name.len());
            let bar_pad = 26_usize.saturating_sub(bar_len);
            let rt_colored = term.rt_color(&rt.name, &rt.name);
            let spaces = " ".repeat(rt_pad);
            println!(
                "    {rt_colored}{spaces}{:>6.1} ms  {}{}{}",
                st.median,
                bar_str,
                " ".repeat(bar_pad),
                extra
            );
        }
        println!();
    }

    Ok(Startup {
        probes: startup_files,
        stats: startup_stats,
    })
}
pub(super) fn measure_benchmarks(
    opts: &Opts,
    runtimes: &[RuntimeInfo],
    benchmarks: &[&BenchDef],
    bench_dir: &Path,
    cache_dirs: &HashMap<String, PathBuf>,
    startup: &Startup,
) -> Result<Vec<RowResult>, Box<dyn std::error::Error>> {
    let mut results: Vec<RowResult> = Vec::new();

    for bench in benchmarks {
        if !opts.json {
            print!("\r  ⏳ Benchmarking: {:<20} ...", bench.name);
            let _ = std::io::Write::flush(&mut std::io::stdout());
        }

        let mut bench_files: HashMap<String, PathBuf> = HashMap::new();
        for rt in runtimes {
            let rel = match rt.engine {
                Engine::Varn { .. } => Some(bench.vn_file()),
                Engine::Python => bench.py_file(),
                Engine::Script => Some(bench.ts_file()),
            };
            if let Some(r) = rel {
                let full = bench_dir.join(r);
                if !full.is_file() {
                    return Err(format!(
                        "benchmark `{}` has no file for {} at {}",
                        bench.name,
                        rt.name,
                        full.display()
                    )
                    .into());
                }
                bench_files.insert(rt.name.clone(), full);
            }
        }

        let present_rts: Vec<&RuntimeInfo> = runtimes
            .iter()
            .filter(|r| bench_files.contains_key(&r.name))
            .collect();

        if present_rts.is_empty() {
            results.push(RowResult {
                bench_name: bench.name.to_string(),
                output_ok: false,
                outputs_by_rt: HashMap::new(),
                total_stats: HashMap::new(),
                work_stats: HashMap::new(),
                best_rival: None,
                rival_work: None,
                uncached: None,
                cached: None,
                versus_base: None,
            });
            continue;
        }

        let mut samples: HashMap<String, Vec<f64>> = HashMap::new();
        let mut last_outputs: HashMap<String, String> = HashMap::new();
        let mut last_sigs: HashMap<String, String> = HashMap::new();

        let mut idle: HashMap<String, Vec<f64>> = HashMap::new();
        for rt in &present_rts {
            samples.insert(rt.name.clone(), Vec::with_capacity(opts.runs));
            idle.insert(rt.name.clone(), Vec::with_capacity(opts.runs));
        }

        for i in 0..opts.runs {
            for k in 0..present_rts.len() {
                let rt = &present_rts[(i + k) % present_rts.len()];
                let file = &bench_files[&rt.name];
                let cdir = &cache_dirs[&rt.name];
                let probe = invoke_once(rt, &startup.probes[&rt.name], cdir)?;
                let run_res = invoke_once(rt, file, cdir)?;
                if i >= opts.warmup {
                    idle.get_mut(&rt.name).unwrap().push(probe.ms);
                    samples.get_mut(&rt.name).unwrap().push(run_res.ms);
                }
                last_outputs.insert(rt.name.clone(), run_res.output);
                last_sigs.insert(rt.name.clone(), run_res.signature);
            }
        }

        let mut unique_sigs = std::collections::HashSet::new();
        let mut empty_sig_rt = Vec::new();
        for rt in &present_rts {
            if let Some(sig) = last_sigs.get(&rt.name) {
                if !sig.is_empty() {
                    unique_sigs.insert(sig.clone());
                } else {
                    empty_sig_rt.push(rt.name.clone());
                }
            }
        }
        let output_ok = unique_sigs.len() <= 1 && empty_sig_rt.is_empty();

        let mut total_stats = HashMap::new();
        let mut work_stats = HashMap::new();
        let offsets: HashMap<String, f64> = present_rts
            .iter()
            .map(|rt| {
                (
                    rt.name.clone(),
                    SampleStats::compute(&idle[&rt.name]).median,
                )
            })
            .collect();

        for rt in &present_rts {
            let s = &samples[&rt.name];
            let tot = SampleStats::compute(s);
            total_stats.insert(rt.name.clone(), tot);

            let su = offsets[&rt.name];
            let work_samples: Vec<f64> = s.iter().map(|&t| (t - su).max(0.0)).collect();
            let wrk = SampleStats::compute(&work_samples);
            work_stats.insert(rt.name.clone(), wrk);
        }

        let mut best_rival: Option<String> = None;
        let mut best_rival_work: Option<f64> = None;

        for rt in &present_rts {
            if !matches!(rt.engine, Engine::Varn { .. })
                && let Some(w) = work_stats.get(&rt.name)
                && (best_rival_work.is_none() || w.median < best_rival_work.unwrap())
            {
                best_rival = Some(rt.name.clone());
                best_rival_work = Some(w.median);
            }
        }

        let against = |varn_name: &str| {
            let rival = best_rival.as_ref()?;
            paired_comparison(
                samples.get(rival)?,
                offsets[rival],
                samples.get(varn_name)?,
                *offsets.get(varn_name)?,
                seed_of(&format!("{}:{varn_name}", bench.name)),
            )
        };
        let uncached = against("vn");
        let cached = against("vn-cached");
        let versus_base = samples.get("vn-base").and_then(|base| {
            paired_comparison(
                base,
                offsets["vn-base"],
                samples.get("vn")?,
                offsets["vn"],
                seed_of(&format!("{}:base", bench.name)),
            )
        });

        results.push(RowResult {
            bench_name: bench.name.to_string(),
            output_ok,
            outputs_by_rt: last_outputs,
            total_stats,
            work_stats,
            best_rival,
            rival_work: best_rival_work,
            uncached,
            cached,
            versus_base,
        });
    }

    if !opts.json {
        print!("\r{}\r", " ".repeat(60));
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }

    Ok(results)
}
