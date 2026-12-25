use std::cell::{OnceCell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use super::pumps::Pump;
use super::suspend::{Frozen, Suspended};
use crate::exec::ctx::ExecCtx;
use crate::generator::GenState;
use crate::task::{Cancel, Inbox, LazyTask, TaskCell};

const SPARE_CTX_LIMIT: usize = 8;
const HELD_TASKS: usize = 64;
const NESTED_RUNS: usize = 64;

pub(crate) enum Delivery {
    Nothing,
    Settled(Rc<TaskCell>),
    Cancelled,
}

pub(crate) enum Start {
    Fresh(Rc<LazyTask>),
    Resume(Suspended, Delivery),
    Step(Rc<GenState>),
}

pub(crate) struct ReadyTask {
    pub(crate) start: Start,
    pub(crate) output: Rc<TaskCell>,
    pub(crate) step: Option<Rc<GenState>>,
}

struct ParkedTask {
    output: Rc<TaskCell>,
    waiting_on: Rc<TaskCell>,
    held: Suspended,
    step: Option<Rc<GenState>>,
}

struct Cell {
    generation: u32,
    task: Option<ParkedTask>,
}

#[derive(Default)]
struct Parked {
    cells: Vec<Cell>,
    free: Vec<u32>,
    live: usize,
}

impl Parked {
    fn insert(&mut self, task: ParkedTask) -> (u32, u32) {
        self.live += 1;
        match self.free.pop() {
            Some(index) => {
                let cell = &mut self.cells[index as usize];
                cell.task = Some(task);
                (index, cell.generation)
            }
            None => {
                self.cells.push(Cell {
                    generation: 0,
                    task: Some(task),
                });
                (self.cells.len() as u32 - 1, 0)
            }
        }
    }

    fn remove(&mut self, index: u32, generation: u32) -> Option<ParkedTask> {
        let cell = self.cells.get_mut(index as usize)?;
        if cell.generation != generation {
            return None;
        }
        let task = cell.task.take()?;
        cell.generation = cell.generation.wrapping_add(1);
        self.free.push(index);
        self.live -= 1;
        Some(task)
    }
}

#[derive(Default)]
struct Local {
    ready: VecDeque<ReadyTask>,
    parked: Parked,
    #[allow(clippy::vec_box)]
    spare: Vec<Box<ExecCtx>>,
    #[allow(clippy::vec_box)]
    shells: Vec<Box<Frozen>>,
    held: usize,
}

#[derive(Default)]
pub(crate) struct TaskQueue {
    local: RefCell<Local>,
    inbox: Inbox,
    stopping: RefCell<VecDeque<Rc<TaskCell>>>,
    pumps: RefCell<Vec<Pump>>,
    turn: OnceCell<Rc<TaskCell>>,
}

fn place(token: u64) -> (u32, u32) {
    ((token & 0xFFFF_FFFF) as u32, (token >> 32) as u32)
}

fn token(index: u32, generation: u32) -> u64 {
    (u64::from(generation) << 32) | u64::from(index)
}

pub(crate) struct QueueRoots {
    pub(crate) suspended: Vec<*const Suspended>,
    pub(crate) cells: Vec<Rc<TaskCell>>,
    pub(crate) lazies: Vec<Rc<LazyTask>>,
    pub(crate) gens: Vec<Rc<GenState>>,
}

impl TaskQueue {
    pub(crate) fn pumps(&self) -> &RefCell<Vec<Pump>> {
        &self.pumps
    }

    pub(crate) fn turn(&self) -> Rc<TaskCell> {
        Rc::clone(self.turn.get_or_init(TaskCell::yielded))
    }

    pub(crate) fn release(&self) {
        let held = std::mem::take(&mut *self.local.borrow_mut());
        self.stopping.borrow_mut().clear();
        drop(held);
    }

    pub(crate) fn ask_to_stop(&self, cell: &Rc<TaskCell>) {
        self.stopping.borrow_mut().push_back(Rc::clone(cell));
    }

    pub(crate) fn next_to_stop(&self) -> Option<Rc<TaskCell>> {
        self.stopping.borrow_mut().pop_front()
    }

    pub(crate) fn wake(&self, token: u64) {
        self.inbox.borrow_mut().push_back(token);
    }

    pub(crate) fn wait_of(&self, cell: &TaskCell) -> Option<(u64, Rc<TaskCell>)> {
        let token = cell.parked()?;
        let (index, _) = place(token);
        let local = self.local.borrow();
        let parked = local.parked.cells.get(index as usize)?.task.as_ref()?;
        Some((token, Rc::clone(&parked.waiting_on)))
    }

    pub(crate) fn push_ready(&self, task: ReadyTask) {
        self.local.borrow_mut().ready.push_back(task);
    }

    pub(crate) fn pop_ready(&self) -> Option<ReadyTask> {
        self.local.borrow_mut().ready.pop_front()
    }

    pub(crate) fn pop_ready_for(&self, awaited: &Rc<TaskCell>) -> Option<ReadyTask> {
        let mut local = self.local.borrow_mut();
        let next = local.ready.front()?;
        Rc::ptr_eq(&next.output, awaited)
            .then(|| local.ready.pop_front())
            .flatten()
    }

    pub(crate) fn may_nest(&self) -> bool {
        self.pumps.borrow().len() < NESTED_RUNS
    }

    pub(crate) fn may_hold(&self) -> bool {
        let mut local = self.local.borrow_mut();
        let room = local.held < HELD_TASKS;
        local.held += usize::from(room);
        room
    }

    pub(crate) fn let_go(&self) {
        self.local.borrow_mut().held -= 1;
    }

    pub(crate) fn take_spare(&self) -> Option<Box<ExecCtx>> {
        self.local.borrow_mut().spare.pop()
    }

    pub(crate) fn give_spare(&self, ctx: Box<ExecCtx>) {
        let mut local = self.local.borrow_mut();
        if local.spare.len() < SPARE_CTX_LIMIT {
            local.spare.push(ctx);
        }
    }

    pub(crate) fn take_shell(&self) -> Box<Frozen> {
        self.local.borrow_mut().shells.pop().unwrap_or_default()
    }

    pub(crate) fn give_shell(&self, shell: Box<Frozen>) {
        let mut local = self.local.borrow_mut();
        if local.shells.len() < SPARE_CTX_LIMIT {
            local.shells.push(shell);
        }
    }

    pub(crate) fn has_live_parked(&self) -> bool {
        self.local.borrow().parked.live > 0
    }

    pub(crate) fn has_inbox(&self) -> bool {
        !self.inbox.borrow().is_empty()
    }

    pub(crate) fn park(
        &self,
        output: Rc<TaskCell>,
        waiting_on: Rc<TaskCell>,
        held: Suspended,
        step: Option<Rc<GenState>>,
    ) {
        let (index, generation) = self.local.borrow_mut().parked.insert(ParkedTask {
            output: Rc::clone(&output),
            waiting_on: Rc::clone(&waiting_on),
            held,
            step,
        });
        let token = token(index, generation);
        output.set_parked(Some(token));
        waiting_on.watch(&self.inbox, token);
    }

    pub(crate) fn collect_resumes(&self) {
        loop {
            let Some(token) = self.inbox.borrow_mut().pop_front() else {
                return;
            };
            let (index, generation) = place(token);
            let Some(parked) = self.local.borrow_mut().parked.remove(index, generation) else {
                continue;
            };
            parked.output.set_parked(None);
            let delivery = if !parked.waiting_on.is_pending() {
                Delivery::Settled(parked.waiting_on)
            } else if parked.output.cancel() == Cancel::Asked {
                Delivery::Cancelled
            } else {
                self.park(parked.output, parked.waiting_on, parked.held, parked.step);
                continue;
            };
            self.push_ready(ReadyTask {
                start: Start::Resume(parked.held, delivery),
                output: parked.output,
                step: parked.step,
            });
        }
    }

    pub(crate) fn collect_roots(&self) -> QueueRoots {
        let mut guard = self.local.borrow_mut();
        let local = &mut *guard;
        let mut roots = QueueRoots {
            suspended: Vec::new(),
            cells: Vec::new(),
            lazies: Vec::new(),
            gens: Vec::new(),
        };
        for ready in local.ready.iter_mut() {
            roots.cells.push(Rc::clone(&ready.output));
            if let Some(step) = &ready.step {
                roots.gens.push(Rc::clone(step));
            }
            match &mut ready.start {
                Start::Fresh(lazy) => roots.lazies.push(Rc::clone(lazy)),
                Start::Step(state) => roots.gens.push(Rc::clone(state)),
                Start::Resume(held, delivery) => {
                    roots.suspended.push(held);
                    if let Delivery::Settled(cell) = delivery {
                        roots.cells.push(Rc::clone(cell));
                    }
                }
            }
        }
        for cell in local.parked.cells.iter_mut() {
            if let Some(parked) = cell.task.as_mut() {
                roots.suspended.push(&parked.held);
                roots.cells.push(Rc::clone(&parked.output));
                roots.cells.push(Rc::clone(&parked.waiting_on));
                if let Some(step) = &parked.step {
                    roots.gens.push(Rc::clone(step));
                }
            }
        }
        roots
    }
}
