use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};

use vn_jit_image::{CodeImage, JitHelpers};
use vn_types::mir::CompileKind;
use vn_types::{FunctionProto, PendingCompile, VmValue};

use crate::CodeStore;

const WORKER_STACK: usize = 16 << 20;
const MAX_WORKERS: usize = 4;

pub(crate) struct Persist {
    pub store: &'static dyn CodeStore,
    pub generation: u64,
    pub key: u64,
}

pub(crate) struct Job {
    pub proto: Vec<u8>,
    pub constants: Vec<VmValue>,
    pub helpers: JitHelpers,
    pub kind: CompileKind,
    pub persist: Option<Persist>,
}

type Outcome = Result<CodeImage, String>;

struct Order {
    job: Job,
    reply: Sender<Outcome>,
}

struct Ticket {
    reply: Receiver<Outcome>,
    outcome: RefCell<Option<Outcome>>,
}

impl std::fmt::Debug for Ticket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ticket")
    }
}

impl PendingCompile for Ticket {
    fn in_flight(&self) -> bool {
        let mut outcome = self.outcome.borrow_mut();
        if outcome.is_none() {
            *outcome = match self.reply.try_recv() {
                Ok(outcome) => Some(outcome),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("the JIT worker is gone".to_owned())),
            };
        }
        outcome.is_none()
    }
}

pub(crate) fn submit(job: Job) -> Option<Rc<dyn PendingCompile>> {
    let queue = queue()?;
    let (reply, receiver) = channel();
    queue.send(Order { job, reply }).ok()?;
    Some(Rc::new(Ticket {
        reply: receiver,
        outcome: RefCell::new(None),
    }))
}

pub(crate) fn collect(pending: &dyn PendingCompile) -> Option<Outcome> {
    if pending.in_flight() {
        return None;
    }
    let ticket = (pending as &dyn std::any::Any).downcast_ref::<Ticket>();
    Some(
        ticket
            .and_then(|ticket| ticket.outcome.borrow_mut().take())
            .unwrap_or_else(|| Err("unknown JIT ticket".to_owned())),
    )
}

fn queue() -> Option<&'static Sender<Order>> {
    static QUEUE: OnceLock<Option<Sender<Order>>> = OnceLock::new();
    QUEUE.get_or_init(start_workers).as_ref()
}

fn start_workers() -> Option<Sender<Order>> {
    let (sender, receiver) = channel::<Order>();
    let receiver = Arc::new(Mutex::new(receiver));
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let mut started = 0;
    for n in 0..(cores / 4).clamp(1, MAX_WORKERS) {
        let receiver = Arc::clone(&receiver);
        let spawned = std::thread::Builder::new()
            .name(format!("vn-jit-{n}"))
            .stack_size(WORKER_STACK)
            .spawn(move || work(&receiver));
        started += usize::from(spawned.is_ok());
    }
    (started > 0).then_some(sender)
}

fn work(queue: &Mutex<Receiver<Order>>) {
    loop {
        let order = match queue.lock() {
            Ok(queue) => queue.recv(),
            Err(_) => return,
        };
        let Ok(Order { job, reply }) = order else {
            return;
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| run(&job)))
            .unwrap_or_else(|_| Err("the JIT compiler panicked".to_owned()));
        let _ = reply.send(outcome);
    }
}

fn run(job: &Job) -> Outcome {
    let proto: FunctionProto = postcard::from_bytes(&job.proto).map_err(|e| e.to_string())?;
    let image = vn_jit::lower(&proto, &job.constants, job.helpers, job.kind)?;
    if let Some(persist) = &job.persist
        && image.persistable()
        && let Ok(bytes) = postcard::to_allocvec(&image)
    {
        persist.store.store(persist.generation, persist.key, &bytes);
    }
    Ok(image)
}
