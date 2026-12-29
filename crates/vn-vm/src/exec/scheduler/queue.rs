use std::cell::{OnceCell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use super::pumps::{Hosts, Pump};
use super::suspend::{Frozen, Suspended};
use crate::exec::ctx::ExecCtx;
use crate::generator::GenState;
use crate::task::{Cancel, Inbox, LazyTask, TaskCell};
use crate::value::VmValue;

const SPARE_CTX_LIMIT: usize = 8;
const HELD_TASKS: usize = 64;
const NESTED_RUNS: usize = 64;

pub(crate) enum Delivery {
    Nothing,
    Settled(Rc<TaskCell>),
    Cancelled,
}

pub(crate) enum Start {
    Fresh(Box<LazyTask>),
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
    unscanned: Vec<(u32, u32)>,
    scanned_once: Vec<(u32, u32)>,
}

impl Parked {
    fn insert(&mut self, task: ParkedTask) -> (u32, u32) {
        self.live += 1;
        let place = match self.free.pop() {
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
        };
        self.unscanned.push(place);
        place
    }

    fn at(&self, (index, generation): (u32, u32)) -> Option<&ParkedTask> {
        let cell = self.cells.get(index as usize)?;
        cell.task.as_ref().filter(|_| cell.generation == generation)
    }

    fn season(&mut self) {
        let mut seen = std::mem::take(&mut self.scanned_once);
        seen.retain(|&place| self.at(place).is_some_and(|task| task.step.is_some()));
        seen.append(&mut self.unscanned);
        self.scanned_once = seen;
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
struct Ready {
    tasks: VecDeque<ReadyTask>,
    scanned_once: usize,
    settled: usize,
}

impl Ready {
    fn pop_front(&mut self) -> Option<ReadyTask> {
        self.scanned_once = self.scanned_once.saturating_sub(1);
        self.settled = self.settled.saturating_sub(1);
        self.tasks.pop_front()
    }

    fn season(&mut self) {
        self.settled = self.scanned_once;
        let quiet = self.tasks.iter().skip(self.scanned_once);
        self.scanned_once += quiet.take_while(|task| task.is_quiet()).count();
    }
}

impl ReadyTask {
    fn is_quiet(&self) -> bool {
        match self.start {
            Start::Fresh(_) | Start::Resume(..) => self.step.is_none(),
            Start::Step(_) => false,
        }
    }
}

#[derive(Default)]
struct Local {
    ready: Ready,
    parked: Parked,
    #[allow(clippy::vec_box)]
    spare: Vec<Box<ExecCtx>>,
    #[allow(clippy::vec_box)]
    shells: Vec<Box<Frozen>>,
    held: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    Young,
    Whole,
}

#[derive(Default)]
pub(crate) struct TaskQueue {
    local: RefCell<Local>,
    inbox: Inbox,
    stopping: RefCell<VecDeque<Rc<TaskCell>>>,
    pumps: RefCell<Vec<Pump>>,
    hosts: RefCell<Hosts>,
    turn: OnceCell<Rc<TaskCell>>,
    nothing: OnceCell<Rc<TaskCell>>,
}

fn place(token: u64) -> (u32, u32) {
    ((token & 0xFFFF_FFFF) as u32, (token >> 32) as u32)
}

fn token(index: u32, generation: u32) -> u64 {
    (u64::from(generation) << 32) | u64::from(index)
}

#[derive(Default)]
pub(crate) struct QueueRoots {
    pub(crate) suspended: Vec<*const Suspended>,
    pub(crate) cells: Vec<Rc<TaskCell>>,
    pub(crate) lazies: Vec<*const LazyTask>,
    pub(crate) gens: Vec<Rc<GenState>>,
}

impl TaskQueue {
    pub(crate) fn pumps(&self) -> &RefCell<Vec<Pump>> {
        &self.pumps
    }

    pub(super) fn hosts(&self) -> &RefCell<Hosts> {
        &self.hosts
    }

    pub(crate) fn turn(&self) -> Rc<TaskCell> {
        Rc::clone(self.turn.get_or_init(TaskCell::yielded))
    }

    pub(crate) fn nothing(&self) -> Rc<TaskCell> {
        let settled = || TaskCell::settled(Ok(VmValue::null()));
        Rc::clone(self.nothing.get_or_init(settled))
    }

    pub(crate) fn release(&self) {
        let held = std::mem::take(&mut *self.local.borrow_mut());
        let waited = std::mem::take(&mut *self.hosts.borrow_mut());
        self.stopping.borrow_mut().clear();
        drop((held, waited));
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
        self.local.borrow_mut().ready.tasks.push_back(task);
    }

    pub(crate) fn ready_count(&self) -> usize {
        self.local.borrow().ready.tasks.len()
    }

    pub(crate) fn pop_ready(&self) -> Option<ReadyTask> {
        self.local.borrow_mut().ready.pop_front()
    }

    pub(crate) fn pop_ready_for(&self, awaited: &Rc<TaskCell>) -> Option<ReadyTask> {
        let mut local = self.local.borrow_mut();
        let next = local.ready.tasks.front()?;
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

    pub(crate) fn season(&self) {
        let local = &mut *self.local.borrow_mut();
        local.ready.season();
        local.parked.season();
    }

    pub(crate) fn collect_roots(&self, reach: Reach) -> QueueRoots {
        let local = &*self.local.borrow();
        let mut roots = QueueRoots::default();
        let quiet = match reach {
            Reach::Young => local.ready.settled,
            Reach::Whole => 0,
        };
        for ready in local.ready.tasks.iter().skip(quiet) {
            roots.ready(ready);
        }
        let parked = &local.parked;
        match reach {
            Reach::Young => {
                let woken = self.inbox.borrow();
                let woken = woken.iter().map(|&token| place(token));
                let recent = parked.unscanned.iter().chain(&parked.scanned_once);
                for task in recent.copied().chain(woken).filter_map(|p| parked.at(p)) {
                    roots.parked(task);
                }
            }
            Reach::Whole => {
                for task in parked.cells.iter().filter_map(|cell| cell.task.as_ref()) {
                    roots.parked(task);
                }
            }
        }
        roots
    }
}

impl QueueRoots {
    fn ready(&mut self, ready: &ReadyTask) {
        self.cells.push(Rc::clone(&ready.output));
        self.gens.extend(ready.step.iter().map(Rc::clone));
        match &ready.start {
            Start::Fresh(lazy) => self.lazies.push(&**lazy),
            Start::Step(state) => self.gens.push(Rc::clone(state)),
            Start::Resume(held, delivery) => {
                self.suspended.push(held);
                if let Delivery::Settled(cell) = delivery {
                    self.cells.push(Rc::clone(cell));
                }
            }
        }
    }

    fn parked(&mut self, parked: &ParkedTask) {
        self.suspended.push(&parked.held);
        self.cells.push(Rc::clone(&parked.output));
        self.cells.push(Rc::clone(&parked.waiting_on));
        self.gens.extend(parked.step.iter().map(Rc::clone));
    }
}
