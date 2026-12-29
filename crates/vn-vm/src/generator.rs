use std::cell::{Cell, RefCell};
use std::rc::Rc;

use vn_types::register_meta::SlotClass;
use vn_types::ssa::generator_slot;

use crate::closure::{VmClosure, VmUpvalue};
use crate::error::{RuntimeError, VmResult};
use crate::exec::{ExecCtx, VmSuspend};
use crate::frame::CallFrame;
use crate::frame_store::SlotAddr;
use crate::heap::{HeapObj, Owner};
use crate::value::VmValue;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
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
    slots_at: *const Cell<VmValue>,
    closure: Cell<*const VmClosure>,
    outer: Cell<*const GenState>,
    homes: RefCell<Vec<VmValue>>,
    open: RefCell<Vec<(SlotClass, u32, VmUpvalue)>>,
    pub(crate) is_async: bool,
    pub(crate) owner: Owner,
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
        let slots: Box<[Cell<VmValue>]> = (0..size).map(|_| Cell::new(VmValue::null())).collect();
        let slot = |index: u16| &slots[usize::from(index)];
        slot(generator_slot::NEXT).set(VmValue::from_int(0));
        slot(generator_slot::CLOSING).set(VmValue::from_bool(false));
        if let Some((&receiver, given)) = body.args.split_first() {
            slot(generator_slot::RECEIVER).set(receiver);
            let places = &slots[usize::from(generator_slot::FIRST_VALUE)..];
            for (place, &value) in places.iter().zip(given) {
                place.set(value);
            }
        }
        Rc::new(GenState {
            status: Cell::new(Status::Fresh),
            slots_at: slots.as_ptr(),
            slots,
            closure: Cell::new(Rc::as_ptr(&body.closure)),
            outer: Cell::new(std::ptr::null()),
            body: RefCell::new(Some(body)),
            seed,
            claimed: Cell::new(false),
            homes: RefCell::new(Vec::new()),
            open: RefCell::new(Vec::new()),
            is_async,
            owner: Owner::default(),
        })
    }

    pub(crate) fn walk(&self) -> Option<Walk> {
        let seed = self.seed.as_ref()?;
        if !self.claimed.replace(true) {
            return Some(Walk::This);
        }
        Some(Walk::Another(Self::starting(Rc::clone(seed), None)))
    }

    pub(crate) fn is_done(&self) -> bool {
        self.status.get() == Status::Done
    }

    pub(crate) fn is_suspended(&self) -> bool {
        self.status.get() == Status::Suspended
    }

    pub(crate) fn begin_close(&self) {
        self.slot(generator_slot::CLOSING)
            .set(VmValue::from_bool(true));
    }

    fn is_closing(&self) -> bool {
        self.slot(generator_slot::CLOSING).get().as_bool()
    }

    fn has_yielded(&self) -> bool {
        self.slot(generator_slot::NEXT).get().as_int() != 0
    }

    fn cell_offset() -> usize {
        let closure = VmClosure::new(
            Rc::new(vn_types::FunctionProto::default()),
            Vec::new(),
            crate::settings::ExecSettings::default(),
        );
        let held = HeapObj::Generator(Self::new(Rc::new(closure), Vec::new(), None));
        let HeapObj::Generator(state) = &held else {
            unreachable!("the probe builds a generator")
        };
        vn_types::cell::HEADER_BYTES + std::ptr::from_ref(state) as usize - &raw const held as usize
    }

    pub(crate) fn jit_layout() -> vn_jit_image::JitGeneratorLayout {
        use std::mem::offset_of;
        vn_jit_image::JitGeneratorLayout {
            running_off: offset_of!(ExecCtx, jit)
                + offset_of!(crate::exec::ctx::JitState, generator),
            cell_off: Self::cell_offset(),
            status_off: offset_of!(GenState, status),
            suspended: Status::Suspended as usize,
            in_progress: Status::Running as usize,
            slots_off: offset_of!(GenState, slots_at),
            closure_off: offset_of!(GenState, closure),
            outer_off: offset_of!(GenState, outer),
        }
    }

    pub(crate) fn close(&self) {
        self.status.set(Status::Done);
        self.closure.set(std::ptr::null());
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
    pub(crate) fn resume_generator(&mut self, generator: &Rc<GenState>) -> VmResult<VmValue> {
        match self.enter_generator(generator)? {
            Entry::Done(v) => Ok(v),
            Entry::Mounted(depth) => self.run_generator(depth),
        }
    }

    pub(crate) fn enter_generator(&mut self, generator: &Rc<GenState>) -> VmResult<Entry> {
        match generator.status.get() {
            Status::Done => return Ok(Entry::Done(VmValue::null())),
            Status::Running => return Err(RuntimeError::new("generator is already running")),
            Status::Fresh | Status::Suspended => {}
        }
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
            self.stack.adopt_values(alloc, &body.args);
            let mut frame = CallFrame::new_owned(Rc::clone(&body.closure), alloc);
            frame.current_class = body.current_class.clone();
            self.frames.push(frame);
        }
        generator.status.set(Status::Running);
        self.push_generator(generator);
        Ok(Entry::Mounted(depth))
    }

    pub(crate) fn run_generator(&mut self, depth: usize) -> VmResult<VmValue> {
        match self.run_until(depth) {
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
        generator.begin_close();
        let ran = self.resume_generator(generator);
        generator.close();
        ran.map(|_| ())
    }

    pub(crate) fn step_generator_task(&mut self, generator: &Rc<GenState>) -> VmValue {
        let output = crate::task::TaskCell::pending();
        self.queue().push_ready(crate::exec::scheduler::ReadyTask {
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
        if generator.has_yielded() && generator.is_closing() {
            self.pop_generator();
            generator.close();
            return self.step_of(None);
        }
        let item = self.leave_generator(0, returned)?;
        self.step_of((!generator.is_done()).then_some(item))
    }

    pub(crate) fn leave_generator(&mut self, depth: usize, returned: VmValue) -> VmResult<VmValue> {
        self.unwind_to(depth);
        self.settle_generator(returned)
    }

    pub(crate) fn settle_generator(&mut self, returned: VmValue) -> VmResult<VmValue> {
        let Some(generator) = self.pop_generator() else {
            return Err(RuntimeError::new("no generator is running"));
        };
        if !generator.has_yielded() {
            generator.close();
            return Ok(VmValue::null());
        }
        generator.status.set(Status::Suspended);
        self.heap.remember_owner(&generator.owner);
        Ok(returned)
    }

    pub(crate) fn abandon_generator(&mut self, depth: usize) {
        self.unwind_to(depth);
        self.try_handlers.retain(|h| h.frame_depth <= depth);
        self.fail_generator();
    }

    pub(crate) fn fail_generator(&mut self) {
        if let Some(generator) = self.pop_generator() {
            generator.close();
        }
    }

    pub(crate) fn push_generator(&mut self, generator: &Rc<GenState>) {
        generator.outer.set(self.jit.generator);
        self.jit.generator = Rc::as_ptr(generator);
    }

    fn pop_generator(&mut self) -> Option<Rc<GenState>> {
        let generator = self.running_generator()?;
        self.jit.generator = generator.outer.replace(std::ptr::null());
        Some(generator)
    }

    fn running_generator(&self) -> Option<Rc<GenState>> {
        let running = self.jit.generator;
        if running.is_null() {
            return None;
        }
        Some(unsafe {
            Rc::increment_strong_count(running);
            Rc::from_raw(running)
        })
    }

    pub(crate) fn running_generators(&self) -> impl Iterator<Item = &GenState> {
        let mut next = self.jit.generator;
        std::iter::from_fn(move || {
            let generator = unsafe { next.as_ref() }?;
            next = generator.outer.get();
            Some(generator)
        })
    }

    pub fn running_slots(&self) -> *const Cell<VmValue> {
        unsafe { (*self.jit.generator).slots_at }
    }

    pub(crate) fn unwind_to(&mut self, depth: usize) {
        while self.frames.len() > depth {
            let frame = self.frames.pop().expect("a frame above the generator");
            self.drop_frame_storage(frame.base);
        }
    }

    pub fn save_generator_homes(&mut self) {
        let Some(generator) = self.running_generator() else {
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
        let Some(generator) = self.running_generator() else {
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
