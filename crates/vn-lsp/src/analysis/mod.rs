use tokio::sync::mpsc;
use tokio::sync::oneshot;
use vn_modules::library::Distribution;

use std::sync::Arc;
use std::time::Duration;

use crate::db::Documents;
use crate::workspace::Workspace;

pub struct Analyzer {
    pub workspace: Workspace,
}

type Job = Box<dyn FnOnce(&mut Analyzer) + Send>;

pub type ReclaimMemory = fn();

const IDLE_BEFORE_RECLAIM: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub struct AnalysisHandle {
    fg_tx: mpsc::UnboundedSender<Job>,
    bg_tx: mpsc::UnboundedSender<Job>,
    documents: Arc<Documents>,
}

impl AnalysisHandle {
    pub fn spawn(distribution: Distribution, reclaim: ReclaimMemory) -> Self {
        let (fg_tx, mut fg_rx) = mpsc::unbounded_channel::<Job>();
        let (bg_tx, mut bg_rx) = mpsc::unbounded_channel::<Job>();
        let documents = Arc::new(Documents::default());
        let shared = Arc::clone(&documents);
        std::thread::Builder::new()
            .name("vn-analysis".to_owned())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                    .expect("failed to start the analysis thread's runtime");
                rt.block_on(async move {
                    let mut analyzer = Analyzer {
                        workspace: Workspace::new(distribution, shared),
                    };
                    let mut dirty = false;
                    loop {
                        let job = tokio::select! {
                            biased;
                            job = fg_rx.recv() => job,
                            job = bg_rx.recv() => job,
                            () = tokio::time::sleep(IDLE_BEFORE_RECLAIM), if dirty => {
                                reclaim();
                                dirty = false;
                                continue;
                            }
                        };
                        match job {
                            Some(job) => job(&mut analyzer),
                            None => break,
                        }
                        dirty = true;
                    }
                });
            })
            .expect("failed to start the analysis thread");
        Self {
            fg_tx,
            bg_tx,
            documents,
        }
    }

    pub fn documents(&self) -> &Documents {
        &self.documents
    }

    pub async fn run<R, F>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&mut Analyzer) -> R + Send + 'static,
        R: Send + 'static,
    {
        Self::send_and_await(&self.fg_tx, f).await
    }

    pub async fn run_background<R, F>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&mut Analyzer) -> R + Send + 'static,
        R: Send + 'static,
    {
        Self::send_and_await(&self.bg_tx, f).await
    }

    async fn send_and_await<R, F>(tx: &mpsc::UnboundedSender<Job>, f: F) -> Option<R>
    where
        F: FnOnce(&mut Analyzer) -> R + Send + 'static,
        R: Send + 'static,
    {
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(Box::new(move |a| {
            let _ = reply_tx.send(f(a));
        }))
        .ok()?;
        reply_rx.await.ok()
    }

    pub fn submit<F>(&self, f: F)
    where
        F: FnOnce(&mut Analyzer) + Send + 'static,
    {
        let _ = self.fg_tx.send(Box::new(f));
    }
}
