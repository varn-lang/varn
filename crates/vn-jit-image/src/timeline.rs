use std::cell::RefCell;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use vn_types::mir::CompileKind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Request,
    Isa,
    Identity,
    Workers,
    Serialize,
    CacheLoad,
    Queue,
    Decode,
    Lower,
    Emit,
    Ssa,
    Backend,
    Persist,
    Unclaimed,
    Install,
}

impl Stage {
    const ALL: [Stage; 15] = [
        Stage::Request,
        Stage::Isa,
        Stage::Identity,
        Stage::Workers,
        Stage::Serialize,
        Stage::CacheLoad,
        Stage::Queue,
        Stage::Decode,
        Stage::Lower,
        Stage::Emit,
        Stage::Ssa,
        Stage::Backend,
        Stage::Persist,
        Stage::Unclaimed,
        Stage::Install,
    ];

    fn name(self) -> &'static str {
        match self {
            Stage::Request => "request",
            Stage::Isa => "isa",
            Stage::Identity => "identity",
            Stage::Workers => "workers",
            Stage::Serialize => "serialize",
            Stage::CacheLoad => "cache-load",
            Stage::Queue => "queue",
            Stage::Decode => "decode",
            Stage::Lower => "lower",
            Stage::Emit => "emit",
            Stage::Ssa => "ssa",
            Stage::Backend => "backend",
            Stage::Persist => "persist",
            Stage::Unclaimed => "unclaimed",
            Stage::Install => "install",
        }
    }
}

struct Event {
    stage: Stage,
    start: Duration,
    took: Duration,
    thread: String,
    label: String,
}

static ORIGIN: OnceLock<Instant> = OnceLock::new();
static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());

thread_local! {
    static LABEL: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn enabled() -> bool {
    crate::config::config().timeline
}

pub(crate) fn start() {
    ORIGIN.get_or_init(Instant::now);
}

pub fn label_of(name: Option<&str>, kind: CompileKind) -> String {
    if !enabled() {
        return String::new();
    }
    let name = name.unwrap_or("<module>");
    match kind {
        CompileKind::Call => format!("{name} [call]"),
        CompileKind::Loops(nest) => format!("{name} [loops@{nest}]"),
        CompileKind::Resume(ip) => format!("{name} [resume@{ip}]"),
    }
}

pub struct Label(String);

impl Drop for Label {
    fn drop(&mut self) {
        LABEL.with(|current| *current.borrow_mut() = std::mem::take(&mut self.0));
    }
}

pub fn enter(label: String) -> Label {
    Label(LABEL.with(|current| current.replace(label)))
}

pub struct Span {
    stage: Stage,
    start: Option<Instant>,
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            since(self.stage, start);
        }
    }
}

pub fn span(stage: Stage) -> Span {
    Span {
        stage,
        start: enabled().then(Instant::now),
    }
}

pub fn since(stage: Stage, start: Instant) {
    if !enabled() {
        return;
    }
    let took = start.elapsed();
    let origin = *ORIGIN.get_or_init(Instant::now);
    let event = Event {
        stage,
        start: start.saturating_duration_since(origin),
        took,
        thread: std::thread::current().name().unwrap_or("vm").to_owned(),
        label: LABEL.with(|current| current.borrow().clone()),
    };
    if let Ok(mut events) = EVENTS.lock() {
        events.push(event);
    }
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

pub fn report() {
    if !enabled() {
        return;
    }
    let end = ORIGIN.get().map_or(Duration::ZERO, Instant::elapsed);
    let Ok(mut events) = EVENTS.lock() else {
        return;
    };
    events.sort_by_key(|event| event.start);
    eprintln!("jit timeline (ms)");
    eprintln!("     start      took  thread        stage       function");
    for event in events.iter() {
        eprintln!(
            "  {:>8.3}  {:>8.3}  {:<12}  {:<10}  {}",
            millis(event.start),
            millis(event.took),
            event.thread,
            event.stage.name(),
            event.label
        );
    }
    eprintln!("totals (lower includes emit, ssa and backend; request is the VM stall)");
    for stage in Stage::ALL {
        let of_stage = events.iter().filter(|event| event.stage == stage);
        let count = of_stage.clone().count();
        if count > 0 {
            let total: Duration = of_stage.map(|event| event.took).sum();
            eprintln!("  {:<10}  {:>8.3}  x{count}", stage.name(), millis(total));
        }
    }
    eprintln!("program end {:.3}", millis(end));
}
