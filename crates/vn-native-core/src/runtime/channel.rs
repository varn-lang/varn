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

const NEAR_CHANNELS: usize = 8;

type Near = [Option<(u64, std::sync::Arc<ChannelCore>)>; NEAR_CHANNELS];

thread_local! {
    static NEAR: std::cell::RefCell<Near> = const { std::cell::RefCell::new([const { None }; NEAR_CHANNELS]) };
}

fn with_core<R>(id: u64, act: impl FnOnce(&ChannelCore) -> R) -> Option<R> {
    NEAR.with_borrow_mut(|near| {
        let kept = &mut near[id as usize % NEAR_CHANNELS];
        if kept.as_ref().is_none_or(|(held, _)| *held != id) {
            *kept = Some((id, core_of(id)?));
        }
        kept.as_ref().map(|(_, core)| act(core))
    })
}

fn forget(id: u64) {
    registry()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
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

pub fn send(id: u64, val: SendValue) -> SendOutcome {
    with_core(id, |core| core.send(val)).unwrap_or(SendOutcome::Closed)
}

pub fn try_receive(id: u64) -> RecvOutcome {
    let received = with_core(id, ChannelCore::try_receive).unwrap_or(RecvOutcome::Closed);
    if matches!(received, RecvOutcome::Closed) {
        forget(id);
    }
    received
}

impl ChannelCore {
    fn send(&self, mut val: SendValue) -> SendOutcome {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.closed {
            return SendOutcome::Closed;
        }

        while let Some(waiter) = st.recv_waiters.pop_front() {
            val = match waiter.offer(Ok(val)) {
                Ok(()) => return SendOutcome::Sent,
                Err(Ok(undelivered) | Err(undelivered)) => undelivered,
            };
        }
        if st.queue.len() < self.capacity {
            st.queue.push_back(val);
            return SendOutcome::Sent;
        }
        let task = HostPromise::pending();
        st.send_waiters.push_back((val, task.clone()));
        SendOutcome::Parked(task)
    }

    fn try_receive(&self) -> RecvOutcome {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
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
}

pub fn close(id: u64) {
    let Some(core) = core_of(id) else { return };
    let mut st = core.state.lock().unwrap_or_else(|e| e.into_inner());
    if st.closed {
        return;
    }
    st.closed = true;
    let drained = st.queue.is_empty();
    let recvs: Vec<HostPromise> = st.recv_waiters.drain(..).collect();
    let sends: Vec<(SendValue, HostPromise)> = st.send_waiters.drain(..).collect();
    drop(st);
    if drained {
        forget(id);
    }
    for w in recvs {
        w.reject(SendValue::Null);
    }
    for (_, w) in sends {
        w.resolve(SendValue::Bool(false));
    }
}
