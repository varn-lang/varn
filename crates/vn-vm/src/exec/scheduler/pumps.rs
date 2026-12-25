use std::cell::RefCell;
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

struct Hosts {
    wakes: Arc<WakeQueue>,
    cells: Vec<Option<Rc<TaskCell>>>,
    free: Vec<u32>,
    outstanding: usize,
    unscanned: Vec<u32>,
    scanned_once: Vec<u32>,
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
}

thread_local! {
    static HOSTS: RefCell<Option<Hosts>> = const { RefCell::new(None) };
}

fn with_hosts<R>(f: impl FnOnce(&mut Hosts) -> R) -> R {
    HOSTS.with(|hosts| {
        let mut guard = hosts.borrow_mut();
        let state = guard.get_or_insert_with(|| Hosts {
            wakes: WakeQueue::new(),
            cells: Vec::new(),
            free: Vec::new(),
            outstanding: 0,
            unscanned: Vec::new(),
            scanned_once: Vec::new(),
        });
        f(state)
    })
}

pub(crate) fn adopt_host(cell: Rc<TaskCell>, promise: &HostPromise) {
    let (wakes, index) = with_hosts(|hosts| {
        hosts.outstanding += 1;
        let index = match hosts.free.pop() {
            Some(index) => {
                hosts.cells[index as usize] = Some(cell);
                index
            }
            None => {
                hosts.cells.push(Some(cell));
                hosts.cells.len() as u32 - 1
            }
        };
        hosts.unscanned.push(index);
        (Arc::clone(&hosts.wakes), index)
    });
    promise.watch(WakeToken::new(&wakes, u64::from(index)));
}

pub(crate) fn season(queue: &TaskQueue) {
    queue.season();
    with_hosts(Hosts::season);
}

pub(crate) fn host_generation() -> u64 {
    with_hosts(|hosts| hosts.wakes.generation())
}

pub(crate) fn host_wait(entered: u64, done: impl Fn() -> bool) {
    let wakes = with_hosts(|hosts| Arc::clone(&hosts.wakes));
    wakes.wait_past(entered, done);
}

pub(crate) fn drain_hosts() -> Vec<Rc<TaskCell>> {
    with_hosts(|hosts| {
        if hosts.outstanding == 0 {
            return Vec::new();
        }
        let mut tokens = std::collections::VecDeque::new();
        hosts.wakes.drain_into(&mut tokens);
        let mut done = Vec::with_capacity(tokens.len());
        for token in tokens {
            let index = token as u32;
            if let Some(cell) = hosts.cells.get_mut(index as usize).and_then(Option::take) {
                hosts.outstanding -= 1;
                hosts.free.push(index);
                done.push(cell);
            }
        }
        done
    })
}

pub(super) fn has_pending_hosts() -> bool {
    with_hosts(|hosts| hosts.outstanding > 0)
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
    with_hosts(|hosts| hosts.collect_into(reach, &mut scope.cells));
    scope
}
