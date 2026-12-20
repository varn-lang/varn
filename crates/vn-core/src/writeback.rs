use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};

type Write = Box<dyn FnOnce() + Send>;

static PENDING: Mutex<usize> = Mutex::new(0);
static IDLE: Condvar = Condvar::new();

pub fn defer(write: impl FnOnce() + Send + 'static) {
    let Some(writer) = writer() else {
        write();
        return;
    };
    *PENDING.lock().unwrap_or_else(PoisonError::into_inner) += 1;
    if let Err(refused) = writer.send(Box::new(write)) {
        run(refused.0);
    }
}

pub fn drain() {
    let pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner);
    drop(
        IDLE.wait_while(pending, |pending| *pending > 0)
            .unwrap_or_else(PoisonError::into_inner),
    );
}

fn writer() -> Option<&'static Sender<Write>> {
    static WRITER: OnceLock<Option<Sender<Write>>> = OnceLock::new();
    WRITER
        .get_or_init(|| {
            let (sender, receiver) = channel::<Write>();
            std::thread::Builder::new()
                .name("vn-writeback".to_owned())
                .spawn(move || receiver.into_iter().for_each(run))
                .ok()
                .map(|_| sender)
        })
        .as_ref()
}

fn run(write: Write) {
    let _ = catch_unwind(AssertUnwindSafe(write));
    let mut pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner);
    *pending -= 1;
    if *pending == 0 {
        IDLE.notify_all();
    }
}
