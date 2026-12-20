use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use vn_jit_image::timeline::{self, Stage};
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

impl Persist {
    pub(crate) fn save(self, image: &CodeImage, label: String) {
        if image.persistable()
            && let Ok(bytes) = postcard::to_allocvec(image)
        {
            vn_core::writeback::defer(move || {
                let _label = timeline::enter(label);
                let _timed = timeline::span(Stage::Persist);
                self.store.store(self.generation, self.key, &bytes);
            });
        }
    }
}

pub(crate) struct Job {
    pub label: String,
    pub proto: Vec<u8>,
    pub constants: Vec<VmValue>,
    pub helpers: JitHelpers,
    pub kind: CompileKind,
    pub persist: Option<Persist>,
}

type Outcome = Result<CodeImage, String>;

struct Done {
    outcome: Outcome,
    at: Instant,
}

struct Order {
    job: Job,
    sent: Instant,
    reply: Sender<Done>,
}

struct Ticket {
    reply: Receiver<Done>,
    done: RefCell<Option<Done>>,
}

impl std::fmt::Debug for Ticket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ticket")
    }
}

impl PendingCompile for Ticket {
    fn in_flight(&self) -> bool {
        let mut done = self.done.borrow_mut();
        if done.is_none() {
            *done = match self.reply.try_recv() {
                Ok(done) => Some(done),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Done {
                    outcome: Err("the JIT worker is gone".to_owned()),
                    at: Instant::now(),
                }),
            };
        }
        done.is_none()
    }
}

pub(crate) fn submit(job: Job) -> Option<Rc<dyn PendingCompile>> {
    let queue = queue()?;
    let (reply, receiver) = channel();
    let sent = Instant::now();
    queue.send(Order { job, sent, reply }).ok()?;
    Some(Rc::new(Ticket {
        reply: receiver,
        done: RefCell::new(None),
    }))
}

pub(crate) fn collect(pending: &dyn PendingCompile) -> Option<Outcome> {
    if pending.in_flight() {
        return None;
    }
    let ticket = (pending as &dyn std::any::Any).downcast_ref::<Ticket>();
    let Some(done) = ticket.and_then(|ticket| ticket.done.borrow_mut().take()) else {
        return Some(Err("unknown JIT ticket".to_owned()));
    };
    timeline::since(Stage::Unclaimed, done.at);
    Some(done.outcome)
}

fn queue() -> Option<&'static Sender<Order>> {
    static QUEUE: OnceLock<Option<Sender<Order>>> = OnceLock::new();
    QUEUE.get_or_init(start_workers).as_ref()
}

fn start_workers() -> Option<Sender<Order>> {
    let _timed = timeline::span(Stage::Workers);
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
        let Ok(Order { job, sent, reply }) = order else {
            return;
        };
        let _label = timeline::enter(job.label.clone());
        timeline::since(Stage::Queue, sent);
        let outcome = catch_unwind(AssertUnwindSafe(|| run(job)))
            .unwrap_or_else(|_| Err("the JIT compiler panicked".to_owned()));
        let _ = reply.send(Done {
            outcome,
            at: Instant::now(),
        });
    }
}

fn run(job: Job) -> Outcome {
    let proto: FunctionProto = {
        let _timed = timeline::span(Stage::Decode);
        postcard::from_bytes(&job.proto).map_err(|e| e.to_string())?
    };
    let image = vn_jit::lower(&proto, &job.constants, job.helpers, job.kind)?;
    if let Some(persist) = job.persist {
        persist.save(&image, job.label);
    }
    Ok(image)
}
