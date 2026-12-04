use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Location {
    Register(usize),
    Slot(u64),
}

#[derive(Clone)]
pub(crate) enum Value {
    Symbol(String),
    Copy(Location),
    Unknown,
}

pub(crate) struct Step {
    pub offset: u64,
    pub target: Option<u64>,
    pub falls_through: bool,
    pub is_call: bool,
    pub through: Option<Location>,
    pub write: Option<(Location, Value)>,
}

impl Step {
    #[cfg(not(target_arch = "x86_64"))]
    pub(crate) fn opaque(offset: u64) -> Self {
        Self {
            offset,
            target: None,
            falls_through: true,
            is_call: false,
            through: None,
            write: None,
        }
    }
}

type Known = BTreeMap<Location, String>;

pub(crate) fn annotate_calls(steps: &[&Step]) -> Vec<Option<String>> {
    let mut before: Vec<Option<Known>> = vec![None; steps.len()];
    let mut pending: Vec<usize> = Vec::new();
    if let Some(first) = before.first_mut() {
        *first = Some(Known::new());
        pending.push(0);
    }
    while let Some(at) = pending.pop() {
        let Some(mut known) = before[at].clone() else {
            continue;
        };
        let step = steps[at];
        apply(step, &mut known);
        let jump = step
            .target
            .and_then(|target| steps.binary_search_by_key(&target, |s| s.offset).ok());
        let next = (step.falls_through && at + 1 < steps.len()).then_some(at + 1);
        for successor in jump.into_iter().chain(next) {
            if meet(&mut before[successor], &known) {
                pending.push(successor);
            }
        }
    }
    steps
        .iter()
        .zip(before)
        .map(|(step, known)| known?.get(&step.through?).cloned())
        .collect()
}

fn apply(step: &Step, known: &mut Known) {
    if step.is_call {
        known.retain(|location, _| survives_call(*location));
    }
    let Some((location, value)) = &step.write else {
        return;
    };
    let name = match value {
        Value::Symbol(name) => Some(name.clone()),
        Value::Copy(from) => known.get(from).cloned(),
        Value::Unknown => None,
    };
    match name {
        Some(name) => known.insert(*location, name),
        None => known.remove(location),
    };
}

fn meet(into: &mut Option<Known>, from: &Known) -> bool {
    let Some(current) = into else {
        *into = Some(from.clone());
        return true;
    };
    let size = current.len();
    current.retain(|location, name| from.get(location) == Some(name));
    current.len() != size
}

#[cfg(target_arch = "x86_64")]
fn survives_call(location: Location) -> bool {
    use iced_x86::Register;
    let mut preserved = vec![
        Register::RBX,
        Register::RBP,
        Register::R12,
        Register::R13,
        Register::R14,
        Register::R15,
    ];
    if cfg!(windows) {
        preserved.extend([Register::RSI, Register::RDI]);
    }
    match location {
        Location::Register(index) => preserved.iter().any(|r| *r as usize == index),
        Location::Slot(_) => true,
    }
}

#[cfg(not(target_arch = "x86_64"))]
fn survives_call(location: Location) -> bool {
    match location {
        Location::Register(_) => false,
        Location::Slot(_) => true,
    }
}
