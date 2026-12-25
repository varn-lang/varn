use std::collections::BinaryHeap;
use std::sync::{Condvar, Mutex, Once};
use std::time::{Duration, Instant};
use vn_types::{value::SendValue, HostPromise};

struct TimerEntry {
    deadline: Instant,
    seq: u64,
    task: HostPromise,
}

impl PartialEq for TimerEntry {
    fn eq(&self, other: &Self) -> bool {
        self.seq == other.seq
    }
}

impl Eq for TimerEntry {}

impl PartialOrd for TimerEntry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TimerEntry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.deadline
            .cmp(&other.deadline)
            .then(self.seq.cmp(&other.seq))
    }
}

struct WheelState {
    queue: BinaryHeap<std::cmp::Reverse<TimerEntry>>,
    seq: u64,
    purge_at: usize,
}

const PURGE_FLOOR: usize = 1024;

struct Wheel {
    state: Mutex<WheelState>,
    wake: Condvar,
}

static WHEEL: Wheel = Wheel {
    state: Mutex::new(WheelState {
        queue: BinaryHeap::new(),
        seq: 0,
        purge_at: PURGE_FLOOR,
    }),
    wake: Condvar::new(),
};

static TIMER_THREAD: Once = Once::new();

fn wheel() -> &'static Wheel {
    TIMER_THREAD.call_once(|| {
        std::thread::Builder::new()
            .name("vn-timer".into())
            .spawn(fire_due)
            .expect("the timer thread must start");
    });
    &WHEEL
}

fn fire_due() {
    let mut guard = WHEEL.state.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let due = take_due(&mut guard);
        if !due.is_empty() {
            drop(guard);
            for task in due {
                task.resolve(SendValue::Null);
            }
            guard = WHEEL.state.lock().unwrap_or_else(|e| e.into_inner());
            continue;
        }
        guard = match guard.queue.peek().map(|entry| entry.0.deadline) {
            None => WHEEL.wake.wait(guard).unwrap_or_else(|e| e.into_inner()),
            Some(deadline) => {
                WHEEL
                    .wake
                    .wait_timeout(guard, deadline.saturating_duration_since(Instant::now()))
                    .unwrap_or_else(|e| e.into_inner())
                    .0
            }
        };
    }
}

pub fn sleep_task(ms: u64) -> HostPromise {
    if ms == 0 {
        return HostPromise::resolved(SendValue::Null);
    }
    let task = HostPromise::pending();
    let deadline = Instant::now() + Duration::from_millis(ms);
    let wheel = wheel();
    let becomes_earliest = {
        let mut guard = wheel.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.purge_if_grown();
        let seq = guard.seq;
        guard.seq = guard.seq.wrapping_add(1);
        let earliest = guard
            .queue
            .peek()
            .is_none_or(|head| deadline < head.0.deadline);
        guard.queue.push(std::cmp::Reverse(TimerEntry {
            deadline,
            seq,
            task: task.clone(),
        }));
        earliest
    };
    if becomes_earliest {
        wheel.wake.notify_one();
    }
    task
}

fn take_due(state: &mut WheelState) -> Vec<HostPromise> {
    let mut due = Vec::new();
    let now = Instant::now();
    while let Some(entry) = state.queue.peek() {
        if entry.0.deadline > now && entry.0.task.is_pending() {
            break;
        }
        let entry = state.queue.pop().unwrap().0;
        if entry.task.is_pending() {
            due.push(entry.task);
        } else {
            PURGED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    due
}

static PURGED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn purged() -> u64 {
    PURGED.load(std::sync::atomic::Ordering::Relaxed)
}

impl WheelState {
    fn purge_if_grown(&mut self) {
        if self.queue.len() < self.purge_at {
            return;
        }
        let before = self.queue.len();
        self.queue.retain(|entry| entry.0.task.is_pending());
        PURGED.fetch_add(
            (before - self.queue.len()) as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
        self.purge_at = PURGE_FLOOR.max(self.queue.len() * 2);
    }
}
