use crate::closure::{VmClosure, VmUpvalue};
use crate::error::{RuntimeError, VmResult};
use crate::exec::ctx::ExecCtx;
use crate::heap::Heap;
use crate::value::VmValue;
use std::rc::Rc;
use vn_types::{FunctionProto, UpvalueSource};

impl ExecCtx {
    pub(crate) fn shared_constants(&mut self, proto: &Rc<FunctionProto>) -> Rc<Vec<VmValue>> {
        let key = Rc::as_ptr(proto) as usize;
        Rc::clone(
            &unsafe { &mut *self.modules.constants.get() }
                .entry(key)
                .or_insert_with(|| {
                    let resolved =
                        Rc::new(crate::exec::calls::resolve_constants(proto, &mut self.heap));
                    (Rc::clone(proto), resolved)
                })
                .1,
        )
    }

    pub fn make_closure(
        &mut self,
        parent: &VmClosure,
        proto_idx: usize,
        base: usize,
        upvalues: impl ExactSizeIterator<Item = UpvalueSource>,
    ) -> VmResult<VmValue> {
        let proto = match parent.proto.chunk.constants.get(proto_idx) {
            Some(vn_types::PoolEntry::Function(p)) => p.clone(),
            Some(
                vn_types::PoolEntry::Literal(_)
                | vn_types::PoolEntry::Shape(_)
                | vn_types::PoolEntry::Layout(_)
                | vn_types::PoolEntry::Variant(_),
            )
            | None => {
                return Err(RuntimeError::new(format!(
                    "MakeClosure: const {proto_idx} is not a function"
                )))
            }
        };
        let proto_ptr = Rc::as_ptr(&proto) as usize;
        let is_static = upvalues.len() == 0;
        if is_static
            && let Some(&(_, cached)) = unsafe { &*self.modules.closures.get() }.get(&proto_ptr)
        {
            return Ok(cached);
        }
        let captured = upvalues
            .map(|src| match src {
                UpvalueSource::Local(reg) => {
                    self.capture_upvalue(self.stack.addr_of(base, reg as usize))
                }
                UpvalueSource::Inherited(idx) => parent.upvalues[idx as usize],
            })
            .collect();
        let constants = self.shared_constants(&proto);
        let mut closure =
            VmClosure::with_upvalues(proto.clone(), captured, constants, self.settings);

        closure.globals = parent.globals;
        let val = self.heap.alloc_vm_closure(Rc::new(closure));
        if is_static {
            unsafe { &mut *self.modules.closures.get() }.insert(proto_ptr, (proto, val));
        }
        Ok(val)
    }
}

pub fn closure_function(value: VmValue, running: &VmClosure, heap: &Heap) -> VmValue {
    let function = heap
        .closure_of(value)
        .filter(|closure| closure.globals.slots == running.globals.slots)
        .map_or(vn_types::ssa::NOT_OF_THIS_MODULE, |closure| {
            closure.proto.function
        });
    VmValue::from_int(i64::from(function))
}

fn upvalue_of(cx: &ExecCtx, closure: VmValue, index: usize) -> VmResult<VmUpvalue> {
    cx.heap
        .closure_of(closure)
        .and_then(|closure| closure.upvalues.get(index).copied())
        .ok_or_else(|| RuntimeError::new("LoadUpvalueOf: the value holds no such capture"))
}

pub fn read_upvalue_of(cx: &ExecCtx, closure: VmValue, index: usize) -> VmResult<VmValue> {
    Ok(upvalue_of(cx, closure, index)?.read(&cx.stack))
}

pub fn write_upvalue_of(
    cx: &mut ExecCtx,
    closure: VmValue,
    index: usize,
    value: VmValue,
) -> VmResult<()> {
    upvalue_of(cx, closure, index)?.write(value, &mut cx.stack, &mut cx.heap)
}
