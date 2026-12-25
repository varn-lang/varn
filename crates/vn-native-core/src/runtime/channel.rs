use rustc_hash::FxHashMap;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use vn_types::value::SendValue;
use vn_types::HostPromise;

pub enum SendOutcome {
    Sent,
    Parked(HostPromise),
    Closed,
}

pub enum RecvOutcome {
    Item(SendValue),
    Parked(HostPromise),
    Closed,
}

#[derive(Default)]
struct ChannelState {
    queue: VecDeque<SendValue>,
    closed: bool,
    recv_waiters: VecDeque<HostPromise>,
    send_waiters: VecDeque<(SendValue, HostPromise)>,
}

struct ChannelCore {
    capacity: usize,
    state: Mutex<ChannelState>,
}

struct Table(Mutex<FxHashMap<u64, std::sync::Arc<ChannelCore>>>);

static REGISTRY: OnceLock<Table> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn registry() -> &'static Table {
    REGISTRY.get_or_init(|| Table(Mutex::new(FxHashMap::default())))
}

fn core_of(id: u64) -> Option<std::sync::Arc<ChannelCore>> {
    registry()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .cloned()
}

pub fn create(capacity: usize) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    registry()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            id,
            std::sync::Arc::new(ChannelCore {
                capacity: capacity.max(1),
                state: Mutex::new(ChannelState::default()),
            }),
        );
    id
}

pub fn send(id: u64, mut val: SendValue) -> SendOutcome {
    let Some(core) = core_of(id) else {
        return SendOutcome::Closed;
    };
    let mut st = core.state.lock().unwrap_or_else(|e| e.into_inner());
    if st.closed {
        return SendOutcome::Closed;
    }

    while let Some(waiter) = st.recv_waiters.pop_front() {
        val = match waiter.offer(Ok(val)) {
            Ok(()) => return SendOutcome::Sent,
            Err(Ok(undelivered) | Err(undelivered)) => undelivered,
        };
    }
    if st.queue.len() < core.capacity {
        st.queue.push_back(val);
        return SendOutcome::Sent;
    }
    let task = HostPromise::pending();
    st.send_waiters.push_back((val, task.clone()));
    SendOutcome::Parked(task)
}

pub fn try_receive(id: u64) -> RecvOutcome {
    let Some(core) = core_of(id) else {
        return RecvOutcome::Closed;
    };
    let mut st = core.state.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = st.queue.pop_front() {
        while let Some((waiting, sender)) = st.send_waiters.pop_front() {
            if sender.offer(Ok(SendValue::Bool(true))).is_ok() {
                st.queue.push_back(waiting);
                break;
            }
        }
        return RecvOutcome::Item(v);
    }
    if st.closed {
        return RecvOutcome::Closed;
    }
    let task = HostPromise::pending();
    st.recv_waiters.push_back(task.clone());
    RecvOutcome::Parked(task)
}

pub fn close(id: u64) {
    let Some(core) = core_of(id) else { return };
    let mut st = core.state.lock().unwrap_or_else(|e| e.into_inner());
    if st.closed {
        return;
    }
    st.closed = true;
    let recvs: Vec<HostPromise> = st.recv_waiters.drain(..).collect();
    let sends: Vec<(SendValue, HostPromise)> = st.send_waiters.drain(..).collect();
    drop(st);
    for w in recvs {
        w.reject(SendValue::Null);
    }
    for (_, w) in sends {
        w.resolve(SendValue::Bool(false));
    }
}
