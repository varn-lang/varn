use std::cell::{Cell, RefCell};
use std::rc::Rc;

use vn_types::register_meta::SlotClass;
use vn_types::ssa::generator_slot;

use crate::closure::{VmClosure, VmUpvalue};
use crate::error::{RuntimeError, VmResult};
use crate::exec::{ExecCtx, VmSuspend};
use crate::frame::CallFrame;
use crate::frame_store::SlotAddr;
use crate::value::VmValue;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Fresh,
    Suspended,
    Running,
    Done,
}

struct Body {
    closure: Rc<VmClosure>,
    args: Vec<VmValue>,
    current_class: Option<Rc<vn_types::ClassObj>>,
}

pub(crate) enum Walk {
    This,
    Another(Rc<GenState>),
}

pub struct GenState {
    status: Cell<Status>,
    body: RefCell<Option<Rc<Body>>>,
    seed: Option<Rc<Body>>,
    claimed: Cell<bool>,
    slots: Box<[Cell<VmValue>]>,
    homes: RefCell<Vec<VmValue>>,
    open: RefCell<Vec<(SlotClass, u32, VmUpvalue)>>,
    pub(crate) is_async: bool,
    closing: Cell<bool>,
    owner: Cell<u64>,
}

impl std::fmt::Debug for GenState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Generator(async={})", self.is_async)
    }
}

impl GenState {
    pub(crate) fn new(
        closure: Rc<VmClosure>,
        args: Vec<VmValue>,
        current_class: Option<Rc<vn_types::ClassObj>>,
    ) -> Rc<Self> {
        let body = Rc::new(Body {
            closure,
            args,
            current_class,
        });
        Self::starting(Rc::clone(&body), Some(body))
    }

    fn starting(body: Rc<Body>, seed: Option<Rc<Body>>) -> Rc<Self> {
        let proto = &body.closure.proto;
        let is_async = proto.is_async;
        let size = proto.state_size.max(generator_slot::FIRST_VALUE);
        Rc::new(GenState {
            status: Cell::new(Status::Fresh),
            slots: (0..size).map(|_| Cell::new(VmValue::null())).collect(),
            body: RefCell::new(Some(body)),
            seed,
            claimed: Cell::new(false),
            homes: RefCell::new(Vec::new()),
            open: RefCell::new(Vec::new()),
            is_async,
            closing: Cell::new(false),
            owner: Cell::new(0),
        })
    }

    pub(crate) fn walk(&self) -> Option<Walk> {
        let seed = self.seed.as_ref()?;
        if !self.claimed.replace(true) {
            return Some(Walk::This);
        }
        Some(Walk::Another(Self::starting(Rc::clone(seed), None)))
    }

    pub(crate) fn set_owner(&self, owner: vn_types::HeapRef) {
        self.owner.set(owner.addr());
    }

    /// The owning generator address, or 0 when none. Non-zero values always
    /// come from `set_owner` with a live `HeapRef`.
    pub(crate) fn owner(&self) -> u64 {
        self.owner.get()
    }

    pub(crate) fn is_done(&self) -> bool {
        self.status.get() == Status::Done
    }

    pub(crate) fn is_suspended(&self) -> bool {
        self.status.get() == Status::Suspended
    }

    pub(crate) fn begin_close(&self) {
        self.closing.set(true);
    }

    pub(crate) fn resume_input(&self) -> VmValue {
        VmValue::from_bool(self.closing.get())
    }

    pub(crate) fn close(&self) {
        self.status.set(Status::Done);
        if let Ok(mut body) = self.body.try_borrow_mut() {
            *body = None;
        }
        self.slots.iter().for_each(|slot| slot.set(VmValue::null()));
        self.homes.borrow_mut().clear();
        self.open.borrow_mut().clear();
    }

    pub(crate) fn trace(&self, value: &mut dyn FnMut(VmValue)) {
        let body = self
            .body
            .try_borrow()
            .expect("a generator body is never borrowed across a collection safepoint");
        let Some(body) = body.as_ref().or(self.seed.as_ref()) else {
            return;
        };
        body.args.iter().for_each(|&v| value(v));
        for upvalue in &body.closure.upvalues {
            value(upvalue.as_value());
        }
        self.slots.iter().for_each(|slot| value(slot.get()));
        self.homes.borrow().iter().for_each(|&v| value(v));
        for (_, _, upvalue) in self.open.borrow().iter() {
            value(upvalue.as_value());
        }
    }

    fn slot(&self, index: u16) -> &Cell<VmValue> {
        &self.slots[usize::from(index)]
    }
}

/// # Safety
/// `frame` must be the slot array of a running generator and `slot` inside it.
pub unsafe fn generator_slot_read(frame: i64, slot: u16) -> VmValue {
    unsafe { (*(frame as *const Cell<VmValue>).add(usize::from(slot))).get() }
}

/// # Safety
/// `frame` must be the slot array of a running generator and `slot` inside it.
pub unsafe fn generator_slot_write(frame: i64, slot: u16, value: VmValue) {
    unsafe { (*(frame as *const Cell<VmValue>).add(usize::from(slot))).set(value) }
}

pub(crate) enum Entry {
    Done(VmValue),
    Mounted(usize),
}

impl ExecCtx {
    pub(crate) fn resume_generator(
        &mut self,
        generator: &Rc<GenState>,
        input: VmValue,
    ) -> VmResult<VmValue> {
        match self.enter_generator(generator, input)? {
            Entry::Done(v) => Ok(v),
            Entry::Mounted(depth) => self.run_generator(depth),
        }
    }

    pub(crate) fn enter_generator(
        &mut self,
        generator: &Rc<GenState>,
        input: VmValue,
    ) -> VmResult<Entry> {
        let point = match generator.status.get() {
            Status::Done => return Ok(Entry::Done(VmValue::null())),
            Status::Running => return Err(RuntimeError::new("generator is already running")),
            Status::Fresh => VmValue::from_int(0),
            Status::Suspended => generator.slot(generator_slot::NEXT).get(),
        };
        if self.call_depth() >= crate::frame::MAX_CALL_DEPTH {
            generator.close();
            return Err(crate::frame::call_depth_exceeded());
        }
        let depth = self.frames.len();
        {
            let body = generator.body.borrow();
            let Some(body) = &*body else {
                return Ok(Entry::Done(VmValue::null()));
            };
            let alloc = self.stack.push_frame(&body.closure.proto);
            self.stack
                .adopt_values(alloc, 0, &body.args, body.args.len());
            let mut frame = CallFrame::new_owned(Rc::clone(&body.closure), alloc);
            frame.current_class = body.current_class.clone();
            self.frames.push(frame);
        }
        generator.status.set(Status::Running);
        generator.slot(generator_slot::RESUME).set(point);
        generator
            .slot(generator_slot::NEXT)
            .set(VmValue::from_int(0));
        generator.slot(generator_slot::INPUT).set(input);
        self.jit.generator_frame = generator.slots.as_ptr();
        self.running_generators.push(Rc::clone(generator));
        Ok(Entry::Mounted(depth))
    }

    pub(crate) fn run_generator(&mut self, depth: usize) -> VmResult<VmValue> {
        let outer = std::mem::replace(&mut self.jit.suspend_buf, std::ptr::null_mut());
        let ran = self.run_until(depth);
        self.jit.suspend_buf = outer;
        match ran {
            Err(e) => {
                self.abandon_generator(depth);
                Err(e)
            }
            Ok(returned) => match self.vm_suspend.take() {
                Some(VmSuspend::Await { .. }) => {
                    self.abandon_generator(depth);
                    Err(RuntimeError::new(
                        "cannot use `await` inside a sync generator — declare it `async function*`",
                    ))
                }
                None => self.leave_generator(depth, returned),
            },
        }
    }

    pub(crate) fn compiled_generator(&mut self, depth: usize) -> Option<usize> {
        if !self.engine.tiering.tiers() {
            return None;
        }
        self.frames[depth]
            .closure()
            .hot_jit_fn(self.engine, &self.settings)
            .map(|entry| entry as usize)
    }

    pub(crate) fn close_generator_state(&mut self, generator: &Rc<GenState>) -> VmResult<()> {
        if !generator.is_suspended() {
            generator.close();
            return Ok(());
        }
        let ran = self.resume_generator(generator, VmValue::from_bool(true));
        generator.close();
        ran.map(|_| ())
    }

    pub(crate) fn step_generator_task(&mut self, generator: &Rc<GenState>) -> VmValue {
        let output = crate::task::TaskCell::pending();
        crate::exec::scheduler::queue_for(self).push_ready(crate::exec::scheduler::ReadyTask {
            start: crate::exec::scheduler::Start::Step(Rc::clone(generator)),
            output: Rc::clone(&output),
            step: None,
        });
        crate::task::alloc_handle(&mut self.heap, output)
    }

    pub(crate) fn finish_step(
        &mut self,
        generator: &Rc<GenState>,
        returned: VmValue,
    ) -> VmResult<VmValue> {
        let yielded = generator.slot(generator_slot::NEXT).get().as_int() != 0;
        if yielded && generator.closing.get() {
            self.running_generators.pop();
            generator.close();
            return self.step_of(None);
        }
        let item = self.leave_generator(0, returned)?;
        self.step_of((!generator.is_done()).then_some(item))
    }

    pub(crate) fn leave_generator(&mut self, depth: usize, returned: VmValue) -> VmResult<VmValue> {
        let Some(generator) = self.running_generators.pop() else {
            return Err(RuntimeError::new("no generator is running"));
        };
        self.unwind_to(depth);
        if generator.slot(generator_slot::NEXT).get().as_int() == 0 {
            generator.close();
            return Ok(VmValue::null());
        }
        generator.status.set(Status::Suspended);
        if generator.owner() != 0 {
            self.heap
                .remember(unsafe { vn_types::HeapRef::from_addr_unchecked(generator.owner()) });
        }
        Ok(returned)
    }

    pub(crate) fn abandon_generator(&mut self, depth: usize) {
        let generator = self.running_generators.pop();
        self.unwind_to(depth);
        self.try_handlers.retain(|h| h.frame_depth <= depth);
        if let Some(generator) = generator {
            generator.close();
        }
    }

    fn unwind_to(&mut self, depth: usize) {
        while self.frames.len() > depth {
            let frame = self.frames.pop().expect("a frame above the generator");
            self.drop_frame_storage(frame.base);
        }
    }

    pub fn save_generator_homes(&mut self) {
        let Some(generator) = self.running_generators.last().cloned() else {
            return;
        };
        let Some(frame) = self.frames.last() else {
            return;
        };
        let (alloc, closure) = (frame.base, frame.clone_closure());
        let mut homes = generator.homes.borrow_mut();
        homes.clear();
        homes.extend(
            closure
                .proto
                .generator_homes
                .iter()
                .map(|&r| self.stack.box_reg(alloc, usize::from(r))),
        );
        let bases = self.stack.allocs[alloc].bases;
        let counts = self.stack.allocs[alloc].layout.counts;
        let owns = |s: &SlotAddr| {
            let c = s.class.index();
            s.idx >= bases[c] && s.idx < bases[c] + counts[c]
        };
        let mut open = generator.open.borrow_mut();
        open.clear();
        for (slot, upvalue) in &self.open_upvalues {
            if owns(slot) {
                upvalue.close(&self.stack, &mut self.heap);
                open.push((slot.class, slot.idx - bases[slot.class.index()], *upvalue));
            }
        }
        if !open.is_empty() {
            self.open_upvalues.retain(|(slot, _)| !owns(slot));
        }
    }

    pub fn restore_generator_homes(&mut self) -> VmResult<()> {
        let Some(generator) = self.running_generators.last().cloned() else {
            return Ok(());
        };
        let Some(frame) = self.frames.last() else {
            return Ok(());
        };
        let (alloc, closure) = (frame.base, frame.clone_closure());
        for (&r, &value) in closure
            .proto
            .generator_homes
            .iter()
            .zip(generator.homes.borrow().iter())
        {
            self.stack.unbox_into_reg(alloc, usize::from(r), value)?;
        }
        let bases = self.stack.allocs[alloc].bases;
        for (class, rel, upvalue) in generator.open.borrow_mut().drain(..) {
            let slot = SlotAddr {
                class,
                idx: bases[class.index()] + rel,
            };
            upvalue.reopen(slot, &mut self.stack);
            self.open_upvalues.push((slot, upvalue));
        }
        self.open_upvalues.sort_by_key(|(slot, _)| *slot);
        Ok(())
    }
}
