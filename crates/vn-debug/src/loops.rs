use std::collections::{BTreeSet, VecDeque};

use crate::provenance::Step;

pub struct LoopCost {
    pub header: u64,
    pub instructions: usize,
}

pub fn shortest_iterations(steps: &[&Step]) -> Vec<LoopCost> {
    let position = |offset: u64| steps.binary_search_by_key(&offset, |step| step.offset).ok();
    let successors: Vec<Vec<usize>> = steps
        .iter()
        .enumerate()
        .map(|(at, step)| {
            let next = (step.falls_through && at + 1 < steps.len()).then_some(at + 1);
            next.into_iter()
                .chain(step.target.and_then(position))
                .collect()
        })
        .collect();
    let headers: BTreeSet<usize> = steps
        .iter()
        .filter_map(|step| step.target.filter(|target| *target <= step.offset))
        .filter_map(position)
        .collect();
    headers
        .into_iter()
        .filter_map(|header| {
            cycle_length(&successors, header).map(|instructions| LoopCost {
                header: steps[header].offset,
                instructions,
            })
        })
        .collect()
}

fn cycle_length(successors: &[Vec<usize>], header: usize) -> Option<usize> {
    let mut seen = vec![false; successors.len()];
    let mut queue = VecDeque::from([(header, 0)]);
    while let Some((at, length)) = queue.pop_front() {
        for &next in &successors[at] {
            if next == header {
                return Some(length + 1);
            }
            if !std::mem::replace(&mut seen[next], true) {
                queue.push_back((next, length + 1));
            }
        }
    }
    None
}
