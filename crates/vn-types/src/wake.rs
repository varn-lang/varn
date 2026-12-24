use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

pub struct WakeQueue {
    tokens: Mutex<VecDeque<u64>>,
    generation: AtomicU64,
    changed: Condvar,
}

impl WakeQueue {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            tokens: Mutex::new(VecDeque::new()),
            generation: AtomicU64::new(0),
            changed: Condvar::new(),
        })
    }

    pub fn push(&self, token: u64) {
        let mut tokens = self.tokens.lock().unwrap_or_else(|e| e.into_inner());
        tokens.push_back(token);
        self.generation.fetch_add(1, Ordering::Release);
        drop(tokens);
        self.changed.notify_all();
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn drain_into(&self, out: &mut VecDeque<u64>) {
        out.append(&mut self.tokens.lock().unwrap_or_else(|e| e.into_inner()));
    }

    pub fn wait_past(&self, entered: u64, done: impl Fn() -> bool) {
        let mut tokens = self.tokens.lock().unwrap_or_else(|e| e.into_inner());
        while !done() && self.generation() == entered {
            tokens = self.changed.wait(tokens).unwrap_or_else(|e| e.into_inner());
        }
    }
}

#[derive(Clone)]
pub struct WakeToken {
    queue: Arc<WakeQueue>,
    token: u64,
}

impl WakeToken {
    pub fn new(queue: &Arc<WakeQueue>, token: u64) -> Self {
        Self {
            queue: Arc::clone(queue),
            token,
        }
    }

    pub fn fire(self) {
        self.queue.push(self.token);
    }
}
