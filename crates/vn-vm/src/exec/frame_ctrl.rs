use super::calls::PreparedCall;
use super::ctx::ExecCtx;
use crate::error::{RuntimeError, VmResult};
use crate::value::VmValue;
use vn_core::CoreSequence;
use vn_types::NativeCtx;

impl ExecCtx {
    pub(crate) fn build_generator(
        &mut self,
        closure: std::rc::Rc<crate::closure::VmClosure>,
        args: Vec<VmValue>,
        current_class: Option<std::rc::Rc<vn_types::ClassObj>>,
    ) -> VmResult<VmValue> {
        let state = crate::generator::GenState::new(closure, args, current_class);
        let sequence = CoreSequence::for_async(state.is_async);
        let cursor = self.alloc_cursor(state);
        let scope = self.heap.cells.pin(Some(cursor.as_heap()));
        let wrapped = self.wrap_sequence(sequence, cursor);
        self.heap.cells.exit_native(scope);
        wrapped
    }

    pub(crate) fn fresh_cursor(&mut self, cursor: VmValue) -> VmResult<VmValue> {
        let state = self
            .heap
            .generator_of(cursor)
            .and_then(|template| template.fresh())
            .ok_or_else(|| RuntimeError::new("fresh$: the cursor has already run"))?;
        Ok(self.alloc_cursor(state))
    }

    fn alloc_cursor(&mut self, state: std::rc::Rc<crate::generator::GenState>) -> VmValue {
        let value = VmValue::from_heap(self.heap.alloc(crate::heap::HeapObj::Generator(state)));
        if value.is_heap()
            && let Some(crate::heap::HeapObj::Generator(g)) = self.heap.get(value.as_heap())
        {
            g.set_owner(value.as_heap());
        }
        value
    }

    fn wrap_sequence(&mut self, sequence: CoreSequence, cursor: VmValue) -> VmResult<VmValue> {
        let class = self.core_export(CoreSequence::MODULE, sequence.name(), Some(cursor))?;
        let Some(crate::heap::HeapObj::Class(class)) = self.heap.get(class.as_heap()) else {
            return Err(RuntimeError::new(format!(
                "'{}' is not a class",
                sequence.name()
            )));
        };
        let class = class.clone();
        let heap = std::ops::DerefMut::deref_mut(&mut self.heap);
        let instance = VmValue::from_heap(heap.alloc_instance(&class).0);
        self.set_field(instance, "_start", cursor);
        Ok(instance)
    }
}

pub(crate) fn resolve_constructor_return(
    ctx: &mut ExecCtx,
    returning_frame_idx: usize,
    val: VmValue,
) -> VmValue {
    if ctx.pending_constructors.is_empty() {
        return val;
    }
    let ctor_pos = ctx
        .pending_constructors
        .iter()
        .rposition(|(idx, _)| *idx == returning_frame_idx);

    match ctor_pos {
        Some(pos) => {
            let (_, instance_nv) = ctx.pending_constructors.remove(pos);
            if val.is_null() {
                instance_nv
            } else {
                val
            }
        }
        None => val,
    }
}

pub fn unwind_to_handler(
    ctx: &mut ExecCtx,
    handler: crate::frame::TryHandler,
    thrown: VmValue,
) -> VmResult<()> {
    while ctx.frames.len() > handler.frame_depth {
        let f = ctx.frames.pop().unwrap();
        ctx.drop_frame_storage(f.base);
    }

    let target = ctx.frames.len() - 1;
    let base = ctx.frames[target].base;
    let nregs = ctx.frames[target].closure().proto.register_count as usize;
    ctx.stack.ensure_frame_size(base, nregs);

    ctx.stack
        .unbox_into_reg(base, handler.err_reg as usize, thrown)?;

    ctx.frames[target].ip = handler.catch_ip;
    Ok(())
}

impl ExecCtx {
    pub fn dispatch_prepared_call(&mut self, call: PreparedCall) -> VmResult<()> {
        match call {
            PreparedCall::Generator {
                closure,
                args,
                current_class,
            } => {
                let value = self.build_generator(closure, args, current_class)?;

                self.stage.clear();
                self.stage.push(value);
            }
            PreparedCall::Frame(frame) => {
                if self.call_depth() >= crate::frame::MAX_CALL_DEPTH {
                    return Err(crate::frame::call_depth_exceeded());
                }
                self.record_call_vm_fast();

                self.frames.push(frame);

                if self.heap.needs_minor_gc() {
                    self.run_minor_gc();
                }

                if self.heap.needs_gc() {
                    self.trigger_gc();
                }
            }
            PreparedCall::Constructor(frame, instance_nv) => {
                if self.call_depth() >= crate::frame::MAX_CALL_DEPTH {
                    return Err(crate::frame::call_depth_exceeded());
                }
                self.record_call_vm_fast();
                let ctor_frame_idx = self.frames.len();
                self.frames.push(frame);
                self.pending_constructors
                    .push((ctor_frame_idx, instance_nv));
            }
            PreparedCall::NativeImmediate(f, mask, arg_count) => {
                self.record_call_native(f, None);
                let result = self
                    .invoke_staged_native(f, mask, arg_count, false)
                    .map_err(RuntimeError::from)?;
                self.stage.clear();
                self.stage.push(result);
            }
            PreparedCall::RawNativeImmediate(f, mask, arg_count) => {
                self.record_call_native(f, None);
                let result = self
                    .invoke_staged_native(f, mask, arg_count, true)
                    .map_err(RuntimeError::from)?;
                self.stage.clear();
                self.stage.push(result);
            }
            PreparedCall::NativeConstructor(f, mask, args, instance_nv) => {
                self.record_call_native(f, None);
                let result = self
                    .invoke_native(f, mask, &args)
                    .map_err(RuntimeError::from)?;
                let nv = if result.is_null() {
                    instance_nv
                } else {
                    result
                };
                self.stage.clear();
                self.stage.push(nv);
            }
            PreparedCall::PushValue(nv) => {
                self.stage.clear();
                self.stage.push(nv);
            }
            PreparedCall::Async(parts) => {
                let nv = crate::task::new_lazy(&mut self.heap, parts);
                self.stage.clear();
                self.stage.push(nv);
            }
        }
        Ok(())
    }
}
