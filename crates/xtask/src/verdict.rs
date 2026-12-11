use super::stats::{Comparison, Outcome, RowResult};
use super::term::Term;

pub(super) fn describe(c: &Comparison) -> String {
    match c.outcome {
        Outcome::Faster => format!("{:.2}x faster [{:.2}-{:.2}]", c.ratio, c.low, c.high),
        Outcome::Slower => format!(
            "{:.2}x slower [{:.2}-{:.2}]",
            1.0 / c.ratio,
            1.0 / c.high,
            1.0 / c.low
        ),
        Outcome::Tied => format!("tied [{:.2}-{:.2}x]", c.low, c.high),
    }
}

pub(super) fn short(c: &Comparison) -> String {
    match c.outcome {
        Outcome::Faster => format!("{:.2}x faster", c.ratio),
        Outcome::Slower => format!("{:.2}x slower", 1.0 / c.ratio),
        Outcome::Tied => "tied".to_string(),
    }
}

pub(super) fn get_verdict_badge(r: &RowResult, term: &Term) -> String {
    if !r.output_ok {
        return term.bold_red("❌ OUTPUT MISMATCH");
    }
    let Some(c) = &r.uncached else {
        return term.gray("--");
    };
    let text = describe(c);
    match c.outcome {
        Outcome::Faster => term.bold_green(&format!("🏆 {text}")),
        Outcome::Slower => term.yellow(&format!("🔻 {text}")),
        Outcome::Tied => term.cyan(&format!("🤝 {text}")),
    }
}

pub(super) fn get_verdict_badge_len(r: &RowResult) -> usize {
    if !r.output_ok {
        return 17;
    }
    match &r.uncached {
        Some(c) => 2 + describe(c).chars().count(),
        None => 2,
    }
}

pub(super) fn get_verdict_text(r: &RowResult) -> String {
    if !r.output_ok {
        return "OUTPUT MISMATCH".to_string();
    }
    r.uncached
        .as_ref()
        .map_or_else(|| "--".to_string(), describe)
}

pub(super) fn get_base_text(r: &RowResult) -> String {
    r.versus_base
        .as_ref()
        .map_or_else(String::new, |c| format!("   vs base: {}", describe(c)))
}

pub(super) fn get_cached_text(r: &RowResult) -> String {
    r.cached.as_ref().map_or_else(|| "--".to_string(), short)
}
