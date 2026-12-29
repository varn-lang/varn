use std::rc::Rc;
use std::sync::Arc;

use vn_types::{HostPromise, WakeQueue, WakeToken};

use super::queue::{Reach, TaskQueue};
use super::suspend::Suspended;
use crate::exec::ctx::ExecCtx;
use crate::task::{LazyTask, TaskCell};

pub(crate) struct Pump {
    ctx: *mut ExecCtx,
    awaited: Rc<TaskCell>,
}

pub(super) struct Hosts {
    wakes: Arc<WakeQueue>,
    cells: Vec<Option<Rc<TaskCell>>>,
    free: Vec<u32>,
    outstanding: usize,
    unscanned: Vec<u32>,
    scanned_once: Vec<u32>,
}

impl Default for Hosts {
    fn default() -> Self {
        Self {
            wakes: WakeQueue::new(),
            cells: Vec::new(),
            free: Vec::new(),
            outstanding: 0,
            unscanned: Vec::new(),
            scanned_once: Vec::new(),
        }
    }
}

impl Hosts {
    fn season(&mut self) {
        self.scanned_once.clear();
        std::mem::swap(&mut self.scanned_once, &mut self.unscanned);
    }

    fn collect_into(&self, reach: Reach, out: &mut Vec<Rc<TaskCell>>) {
        match reach {
            Reach::Young => {
                let recent = self.unscanned.iter().chain(&self.scanned_once);
                out.extend(recent.filter_map(|&at| self.cells[at as usize].clone()));
            }
            Reach::Whole => out.extend(self.cells.iter().flatten().map(Rc::clone)),
        }
    }

    fn adopt(&mut self, cell: Rc<TaskCell>) -> WakeToken {
        self.outstanding += 1;
        let index = match self.free.pop() {
            Some(index) => {
                self.cells[index as usize] = Some(cell);
                index
            }
            None => {
                self.cells.push(Some(cell));
                self.cells.len() as u32 - 1
            }
        };
        self.unscanned.push(index);
        WakeToken::new(&self.wakes, u64::from(index))
    }

    fn drain(&mut self) -> Vec<Rc<TaskCell>> {
        if self.outstanding == 0 {
            return Vec::new();
        }
        let mut tokens = std::collections::VecDeque::new();
        self.wakes.drain_into(&mut tokens);
        let mut done = Vec::with_capacity(tokens.len());
        for token in tokens {
            let index = token as u32;
            if let Some(cell) = self.cells.get_mut(index as usize).and_then(Option::take) {
                self.outstanding -= 1;
                self.free.push(index);
                done.push(cell);
            }
        }
        done
    }
}

pub(crate) fn season(queue: &TaskQueue) {
    queue.season();
    queue.hosts().borrow_mut().season();
}

impl TaskQueue {
    pub(crate) fn adopt_host(&self, cell: Rc<TaskCell>, promise: &HostPromise) {
        let token = self.hosts().borrow_mut().adopt(cell);
        promise.watch(token);
    }

    pub(super) fn host_generation(&self) -> u64 {
        self.hosts().borrow().wakes.generation()
    }

    pub(super) fn host_wait(&self, entered: u64, done: impl Fn() -> bool) {
        let wakes = Arc::clone(&self.hosts().borrow().wakes);
        wakes.wait_past(entered, done);
    }

    pub(super) fn drain_hosts(&self) -> Vec<Rc<TaskCell>> {
        self.hosts().borrow_mut().drain()
    }

    pub(super) fn has_pending_hosts(&self) -> bool {
        self.hosts().borrow().outstanding > 0
    }
}

pub(super) struct PumpGuard(Rc<TaskQueue>);

impl PumpGuard {
    pub(super) fn enter(ctx: &mut ExecCtx, awaited: &Rc<TaskCell>) -> Self {
        let queue = Rc::clone(&ctx.task_queue);
        queue.pumps().borrow_mut().push(Pump {
            ctx,
            awaited: Rc::clone(awaited),
        });
        Self(queue)
    }
}

impl Drop for PumpGuard {
    fn drop(&mut self) {
        self.0.pumps().borrow_mut().pop();
    }
}

pub(crate) struct GcScope {
    pub(crate) owners: Vec<*mut ExecCtx>,
    pub(crate) suspended: Vec<*const Suspended>,
    pub(crate) cells: Vec<Rc<TaskCell>>,
    pub(crate) lazies: Vec<*const LazyTask>,
    pub(crate) gens: Vec<Rc<crate::generator::GenState>>,
}

pub(crate) fn gc_scope(me: &ExecCtx, reach: Reach) -> GcScope {
    let queue = me.queue();
    let mut owners = vec![me as *const ExecCtx as *mut ExecCtx];
    let roots = queue.collect_roots(reach);
    let mut cells = roots.cells;
    for pump in queue.pumps().borrow().iter() {
        cells.push(Rc::clone(&pump.awaited));
        if !owners.contains(&pump.ctx) {
            owners.push(pump.ctx);
        }
    }
    let mut scope = GcScope {
        owners,
        suspended: roots.suspended,
        cells,
        lazies: roots.lazies,
        gens: roots.gens,
    };
    queue.hosts().borrow().collect_into(reach, &mut scope.cells);
    scope
}
