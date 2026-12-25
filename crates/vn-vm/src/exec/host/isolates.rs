use crate::exec::calls::PreparedCall;
use crate::exec::ctx::ExecCtx;
use crate::heap::HeapObj;
use crate::task::{settle, TaskCell};
use crate::value::VmValue;
use std::rc::Rc;
use vn_types::NativeCtx;

pub(crate) enum Invoked {
    Value(VmValue),
    Pushed(usize),
}

impl ExecCtx {
    pub(crate) fn invoke(
        &mut self,
        callee: VmValue,
        window: &[VmValue],
    ) -> crate::error::VmResult<VmValue> {
        if crate::frame::native_stack_low(self.jit.stack_floor) {
            return Err(crate::frame::native_stack_exhausted());
        }
        let was_native = self.heap.cells.suspend_native();
        let result = match self.invoke_pushing(callee, window) {
            Ok(Invoked::Value(v)) => Ok(v),
            Ok(Invoked::Pushed(depth)) => self.run_until(depth),
            Err(e) => Err(e),
        };
        let returned = result
            .as_ref()
            .ok()
            .filter(|v| v.is_heap())
            .map(|v| v.as_heap());
        self.heap.cells.resume(was_native, returned);
        result
    }

    pub(crate) fn invoke_pushing(
        &mut self,
        callee: VmValue,
        window: &[VmValue],
    ) -> crate::error::VmResult<Invoked> {
        self.stage.clear();
        self.stage.extend_from_slice(window);
        let arg_count = window.len();
        let prepared = match self.prepare_call(callee, arg_count) {
            Ok(p) => p,
            Err(e) => {
                self.stage.clear();
                return Err(e);
            }
        };
        self.run_prepared(prepared)
    }

    pub(crate) fn await_call(
        &mut self,
        callee: VmValue,
        window: &[VmValue],
        dest: u16,
    ) -> crate::error::VmResult<crate::exec::ctx_tasks::AwaitStep> {
        self.stage.clear();
        self.stage.extend_from_slice(window);
        let prepared = match self.prepare_call(callee, window.len()) {
            Ok(p) => p,
            Err(e) => {
                self.stage.clear();
                return Err(e);
            }
        };
        let value = match prepared {
            PreparedCall::Async(task) => {
                self.stage.clear();
                if self.call_depth() >= crate::frame::MAX_CALL_DEPTH {
                    return Err(crate::frame::call_depth_exceeded());
                }
                crate::exec::scheduler::mount(self, &task, dest);
                return Ok(crate::exec::ctx_tasks::AwaitStep::Entered);
            }
            PreparedCall::Frame(_)
            | PreparedCall::Constructor(..)
            | PreparedCall::NativeImmediate(..)
            | PreparedCall::RawNativeImmediate(..)
            | PreparedCall::NativeConstructor(..)
            | PreparedCall::PushValue(_)
            | PreparedCall::Generator { .. } => match self.run_prepared(prepared)? {
                Invoked::Value(v) => v,
                Invoked::Pushed(depth) => self.run_until(depth)?,
            },
        };
        self.begin_await(value, dest)
    }

    fn run_prepared(&mut self, prepared: PreparedCall) -> crate::error::VmResult<Invoked> {
        let res = match prepared {
            PreparedCall::NativeImmediate(f, mask, arg_count) => self
                .invoke_staged_native(f, mask, arg_count, false)
                .map_err(crate::error::RuntimeError::from),
            PreparedCall::RawNativeImmediate(f, mask, arg_count) => self
                .invoke_staged_native(f, mask, arg_count, true)
                .map_err(crate::error::RuntimeError::from),
            PreparedCall::Frame(frame) => {
                let depth = self.frames.len();
                self.frames.push(frame);
                self.stage.clear();
                return Ok(Invoked::Pushed(depth));
            }
            PreparedCall::PushValue(nv) => Ok(nv),
            PreparedCall::Async(task) => Ok(crate::task::alloc_lazy(&mut self.heap, task)),
            PreparedCall::Generator {
                closure,
                args,
                current_class,
            } => self.build_generator(closure, args, current_class),
            PreparedCall::Constructor(frame, instance_nv) => {
                let depth = self.frames.len();
                self.frames.push(frame);
                self.pending_constructors.push((depth, instance_nv));
                let _ = self.run_until(depth)?;
                Ok(instance_nv)
            }
            PreparedCall::NativeConstructor(f, mask, args, instance_nv) => {
                let result = self
                    .invoke_native(f, mask, &args)
                    .map_err(crate::error::RuntimeError::from)?;
                let nv = if result.is_null() {
                    instance_nv
                } else {
                    result
                };
                Ok(nv)
            }
        };
        self.stage.clear();
        res.map(Invoked::Value)
    }

    pub(crate) fn task_cell(&self, v: VmValue) -> Option<std::rc::Rc<crate::task::TaskCell>> {
        if !v.is_heap() {
            return None;
        }
        match self.heap.get(v.as_heap()) {
            Some(HeapObj::TaskHandle(cell)) => Some(std::rc::Rc::clone(cell)),
            Some(
                HeapObj::Str(_)
                | HeapObj::Array(_)
                | HeapObj::Tuple(_)
                | HeapObj::Object(_)
                | HeapObj::Buffer(_)
                | HeapObj::Module(_)
                | HeapObj::FrozenModule(_)
                | HeapObj::VmClosure(_)
                | HeapObj::Class(_)
                | HeapObj::NativeFn(..)
                | HeapObj::BoundMethod(_)
                | HeapObj::Map(_)
                | HeapObj::Set(_)
                | HeapObj::Task(_)
                | HeapObj::Range(_)
                | HeapObj::BigInt(_)
                | HeapObj::Decimal(_)
                | HeapObj::Generator(_)
                | HeapObj::Spread(_)
                | HeapObj::Upvalue(_),
            )
            | None => None,
        }
    }

    pub(crate) fn lazy_task(&self, v: VmValue) -> Option<Rc<crate::task::LazyTask>> {
        match self.heap.heap_ref(v).and_then(|at| self.heap.get(at)) {
            Some(HeapObj::Task(lazy)) => Some(Rc::clone(lazy)),
            Some(_) | None => None,
        }
    }

    fn start_task(
        &mut self,
        v: VmValue,
    ) -> Result<Option<std::rc::Rc<crate::task::TaskCell>>, String> {
        let Some(lazy) = self.lazy_task(v) else {
            return Ok(None);
        };
        if !lazy.start() {
            return Err(crate::task::STARTED_TWICE.to_string());
        }
        let output = crate::task::TaskCell::pending();
        crate::exec::scheduler::enqueue_detached(self, lazy, std::rc::Rc::clone(&output));
        Ok(Some(output))
    }

    fn spawn_if_task(&mut self, v: VmValue) -> Result<Option<VmValue>, String> {
        if self.task_cell(v).is_some() {
            return Ok(Some(v));
        }
        let started = self.start_task(v)?;
        Ok(started.map(|output| crate::task::alloc_handle(&mut self.heap, output)))
    }

    pub(super) fn spawn_internal(
        &mut self,
        callee: VmValue,
        args: &[VmValue],
    ) -> Result<VmValue, String> {
        if let Some(handle) = self.spawn_if_task(callee)? {
            return Ok(handle);
        }
        let result = self.call_vm(callee, args).map_err(|e| e.message)?;
        if let Some(handle) = self.spawn_if_task(result)? {
            return Ok(handle);
        }
        Ok(self.task_resolved(result))
    }
}

pub(super) fn gather_tasks(
    ctx: &mut ExecCtx,
    tasks: VmValue,
    rule: vn_types::GatherRule,
) -> Result<VmValue, String> {
    if !ctx.is_array(tasks) {
        return Err("parallel: argument must be an array".to_string());
    }
    let count = ctx.array_len(tasks);
    let given: Vec<VmValue> = (0..count)
        .map(|index| ctx.array_get(tasks, index).unwrap_or_else(VmValue::null))
        .collect();
    let results = ctx.heap.alloc_array_vm(vn_core::ArrayStorage::Boxed, given);
    let parent = TaskCell::gather_of(rule, results, count);
    let handle = crate::task::alloc_handle(&mut ctx.heap, Rc::clone(&parent));
    if count == 0 {
        settle(ctx, &parent, Ok(results));
    }
    Ok(handle)
}
