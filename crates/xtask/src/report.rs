use super::args::Opts;
use super::stats::{Comparison, Outcome, RowResult, SampleStats};
use super::term::Term;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Serialize)]
pub(super) struct JsonReport {
    pub(super) cpu: String,
    pub(super) runtimes: Vec<String>,
    pub(super) provenance: Vec<String>,
    pub(super) runs: usize,
    pub(super) warmup: usize,
    pub(super) startup: HashMap<String, SampleStats>,
    pub(super) benchmarks: Vec<JsonBenchRow>,
}

#[derive(Debug, Serialize)]
pub(super) struct JsonBenchRow {
    pub(super) name: String,
    pub(super) output_ok: bool,
    pub(super) verdict: String,
    pub(super) uncached: Option<Comparison>,
    pub(super) cached: Option<Comparison>,
    pub(super) versus_base: Option<Comparison>,
    pub(super) rival: Option<String>,
    pub(super) rival_work: Option<f64>,
    pub(super) stats: HashMap<String, SampleStats>,
    pub(super) work_stats: HashMap<String, SampleStats>,
}

pub(super) struct Meta {
    pub(super) cpu: String,
    pub(super) rt_names: Vec<String>,
    pub(super) provenance: Vec<String>,
}

pub(super) fn print_header(term: &Term, opts: &Opts, meta: &Meta) {
    let Meta {
        cpu,
        rt_names,
        provenance,
    } = meta;
    if opts.json {
        return;
    }
    println!();
    let box_width = 80_usize;
    println!("  {}", term.gray(&format!("┌{}┐", "─".repeat(box_width))));
    let title_plain = "⚡ Varn Benchmark Suite — Comparative Performance Matrix";
    let pad_title = (box_width - 4).saturating_sub(title_plain.chars().count());
    println!(
        "  {}  {}{}{}",
        term.gray("│"),
        term.bold_cyan(title_plain),
        " ".repeat(pad_title),
        term.gray("│")
    );
    let info_line1 = format!(
        "Host: {}   •   Runs: {} ({} warmup)",
        cpu, opts.runs, opts.warmup
    );
    let pad_info1 = (box_width - 4).saturating_sub(info_line1.chars().count());
    println!(
        "  {}  {}{}{}",
        term.gray("│"),
        term.gray(&info_line1),
        " ".repeat(pad_info1),
        term.gray("│")
    );

    let info_line2 = format!("Runtimes: {}", rt_names.join(", "));
    let pad_info2 = (box_width - 4).saturating_sub(info_line2.chars().count());
    println!(
        "  {}  {}{}{}",
        term.gray("│"),
        term.cyan(&info_line2),
        " ".repeat(pad_info2),
        term.gray("│")
    );

    for line in provenance {
        let line = &fit(line, box_width - 4);
        let pad = (box_width - 4).saturating_sub(line.chars().count());
        println!(
            "  {}  {}{}{}",
            term.gray("│"),
            term.gray(line),
            " ".repeat(pad),
            term.gray("│")
        );
    }

    println!("  {}", term.gray(&format!("└{}┘", "─".repeat(box_width))));
    println!();
}

fn fit(text: &str, width: usize) -> String {
    let count = text.chars().count();
    if count <= width {
        return text.to_string();
    }
    let tail: String = text.chars().skip(count - (width - 1)).collect();
    format!("…{tail}")
}

pub(super) fn print_scoreboard(
    term: &Term,
    opts: &Opts,
    results: &[RowResult],
    startup_stats: &HashMap<String, SampleStats>,
) {
    if opts.json {
        return;
    }
    let tally = |pick: fn(&RowResult) -> Option<&Comparison>| {
        let mut counts = (0, 0, 0);
        for r in results.iter().filter(|r| r.output_ok) {
            match pick(r).map(|c| c.outcome) {
                Some(Outcome::Faster) => counts.0 += 1,
                Some(Outcome::Slower) => counts.2 += 1,
                Some(Outcome::Tied) | None => counts.1 += 1,
            }
        }
        counts
    };
    let (vn_wins, tied, rival_wins) = tally(|r| r.uncached.as_ref());
    let (cached_wins, cached_tied, cached_losses) = tally(|r| r.cached.as_ref());
    let mismatches = results.iter().filter(|r| !r.output_ok).count();

    let su_speedup = if let (Some(v), Some(b)) = (startup_stats.get("vn"), startup_stats.get("bun"))
    {
        b.median / v.median.max(0.1)
    } else {
        1.0
    };

    let box_width = 80_usize;
    println!("  {}", term.gray(&format!("┌{}┐", "─".repeat(box_width))));
    let title_line = format!(
        "📊 SCOREBOARD:   🏆 {} Wins   •   🤝 {} Tied   •   🔻 {} Rivals",
        vn_wins, tied, rival_wins
    );
    let title_colored = format!(
        "{}   {} {}   •   {} {}   •   {} {}",
        term.bold_white("📊 SCOREBOARD:"),
        "🏆",
        term.bold_green(&format!("{vn_wins} Wins")),
        "🤝",
        term.cyan(&format!("{tied} Tied")),
        "🔻",
        term.yellow(&format!("{rival_wins} Rivals"))
    );
    let pad_title = (box_width - 4).saturating_sub(title_line.chars().count());
    println!(
        "  {}  {}{}  {}",
        term.gray("│"),
        title_colored,
        " ".repeat(pad_title),
        term.gray("│")
    );

    let cached_plain = format!(
        "   with JIT cache:   🏆 {cached_wins} Wins   •   🤝 {cached_tied} Tied   •   🔻 {cached_losses} Rivals"
    );
    let pad_cached = (box_width - 4).saturating_sub(cached_plain.chars().count());
    println!(
        "  {}  {}{}  {}",
        term.gray("│"),
        term.gray(&cached_plain),
        " ".repeat(pad_cached),
        term.gray("│")
    );

    let integrity = if mismatches == 0 {
        term.bold_green("100% Verified (Zero mismatches)")
    } else {
        term.bold_red(&format!("{mismatches} MISMATCHES"))
    };
    let sub_colored = format!(
        "🚀 Startup: {} faster than Bun   •   Integrity: {}",
        term.bold_green(&format!("{:.1}x", su_speedup)),
        integrity
    );
    let sub_plain = format!(
        "🚀 Startup: {:.1}x faster than Bun   •   Integrity: {}",
        su_speedup,
        if mismatches == 0 {
            "100% Verified (Zero mismatches)"
        } else {
            "MISMATCHES"
        }
    );
    let pad_sub = (box_width - 4).saturating_sub(sub_plain.chars().count());
    println!(
        "  {}  {}{}  {}",
        term.gray("│"),
        sub_colored,
        " ".repeat(pad_sub),
        term.gray("│")
    );
    println!("  {}", term.gray(&format!("└{}┘", "─".repeat(box_width))));
    println!();
}
