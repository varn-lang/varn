use super::calls_static::{hand_off, settle, Handoff};
use crate::exec::ctx::ExecCtx;
use crate::value::VmValue;
use vn_jit_image::NATIVE_FRAMELESS;

#[vn_macros::jit_slow(field = "jit_call_direct_cached")]
pub(crate) extern "C" fn jit_call_direct_cached(
    ctx: *mut ExecCtx,
    callee_tag: u64,
    callee_payload: u64,
    site: *mut vn_types::chunk::DirectCallSlot,
    window: *const VmValue,
    total: usize,
    out: *mut usize,
    shape_id: u64,
) -> usize {
    use crate::exec::host::isolates::Invoked;
    unsafe {
        let ctx_ref = &mut *ctx;
        let callee = VmValue::from_raw_parts(callee_tag, callee_payload);
        if !site.is_null() {
            fill_direct_site(ctx_ref, callee, site, shape_id);
        }
        let window = std::slice::from_raw_parts(window, total);
        let handoff = match ctx_ref.invoke_pushing(callee, window) {
            Ok(Invoked::Value(v)) => Handoff::Ran(Ok(v)),
            Ok(Invoked::Pushed(depth)) => hand_off(ctx_ref, depth, out),
            Err(e) => Handoff::Ran(Err(e)),
        };
        settle(ctx_ref, handoff)
    }
}

fn fill_direct_site(
    ctx: &mut ExecCtx,
    callee: VmValue,
    site: *mut vn_types::chunk::DirectCallSlot,
    shape_id: u64,
) {
    unsafe {
        let slot = &mut *site;
        let fill = (|| {
            if !callee.is_heap() {
                return None;
            }
            let heap_idx = callee.as_heap();
            let crate::heap::HeapObj::VmClosure(nc) = ctx.heap.get(heap_idx)? else {
                return None;
            };
            if nc.proto.is_generator || nc.proto.is_async {
                return None;
            }
            let entry = nc.proto.jit_native.get();
            if entry == 0 {
                return None;
            }
            if nc.proto.jit_epoch.get() != crate::clif_link::current_epoch() {
                return None;
            }
            let sig = nc.proto.jit_native_sig.get();
            if sig & !NATIVE_FRAMELESS != shape_id {
                return None;
            }
            let closure = std::rc::Rc::as_ptr(nc) as usize;
            Some((entry, sig, closure))
        })();
        match fill {
            Some((entry, sig, closure)) => {
                let epoch = crate::clif_link::current_epoch();
                slot.tag = callee.raw_tag();
                slot.payload = callee.raw_payload();
                slot.entry = entry;
                slot.epoch = epoch;
                slot.sig = sig;
                slot.closure = closure;
            }
            None => {
                slot.tag = u64::MAX;
                slot.payload = u64::MAX;
                slot.entry = 0;
                slot.epoch = 0;
                slot.sig = 0;
                slot.closure = 0;
            }
        }
    }
}
#[vn_macros::jit_slow(field = "jit_call_method_cached_window")]
pub(crate) extern "C" fn jit_call_method_cached_window(
    ctx: *mut ExecCtx,
    class_ptr: usize,
    entry_id: u32,
    slot: u16,
    kind: u8,
    ver: u8,
    name_idx: usize,
    cs: usize,
    window: *const VmValue,
    total: usize,
    out: *mut usize,
) -> usize {
    use std::sync::atomic::Ordering;
    use vn_types::chunk::ICKind;
    unsafe {
        let ctx_ref = &mut *ctx;
        let caller_depth = ctx_ref.frames.len();
        let frame_idx = caller_depth - 1;
        let closure_ref = ctx_ref.frames[frame_idx].closure().clone();
        let window = std::slice::from_raw_parts(window, total);
        let args = crate::exec::method_args::MethodArgs::Boxed(&window[1..]);
        let this_val = window[0];

        let fast = (|| {
            if class_ptr == 0
                || (kind != ICKind::NATIVE_VTABLE_METHOD && kind != ICKind::VM_VTABLE_METHOD)
                || !this_val.is_heap()
            {
                return None;
            }
            let inst = ctx_ref.heap.instance(this_val.as_heap())?;
            if inst.class_id != entry_id {
                return None;
            }
            let cls = &*(class_ptr as *const vn_types::value::ClassObj);
            if cls.id != entry_id
                || (!cls.is_frozen()
                    && (cls.vtable_version.load(Ordering::Relaxed) & 0xFF) as u8 != ver)
            {
                return None;
            }
            let vtable = &*cls.vtable.as_ptr();
            let method = *vtable.get(slot as usize)?;
            if kind == ICKind::NATIVE_VTABLE_METHOD {
                let (f, _, mask) = ctx_ref.heap.native_of(method)?;
                Some(FastMethod::Native(f, mask))
            } else {
                let nc = ctx_ref.heap.closure_of(method)?;
                if nc.proto.is_generator || nc.proto.is_async || args.len() > nc.proto.arity {
                    return None;
                }

                let owned: std::rc::Rc<vn_types::value::ClassObj> = {
                    let rc = std::rc::Rc::from_raw(class_ptr as *const vn_types::value::ClassObj);
                    let out = std::rc::Rc::clone(&rc);
                    std::mem::forget(rc);
                    out
                };
                Some(FastMethod::Vm(nc.clone(), owned))
            }
        })();

        enum FastMethod {
            Native(vn_types::NativeFn, u64),
            Vm(
                std::rc::Rc<crate::closure::VmClosure>,
                std::rc::Rc<vn_types::value::ClassObj>,
            ),
        }
        let outcome = match fast {
            Some(FastMethod::Native(f, mask)) => {
                ctx_ref.record_ic_hit_callmethod();
                ctx_ref.call_native_method(f, mask, this_val, args, "")
            }
            Some(FastMethod::Vm(nc, owner_rc)) => {
                ctx_ref.record_ic_hit_callmethod();
                ctx_ref.invoke_vm_method_fast(nc, Some(owner_rc), this_val, args, "")
            }
            None => {
                return fallback_method_call(
                    ctx_ref,
                    caller_depth,
                    frame_idx,
                    &closure_ref,
                    this_val,
                    name_idx,
                    cs,
                    args,
                    out,
                )
            }
        };
        finish_method_outcome(ctx_ref, caller_depth, outcome, out)
    }
}

unsafe fn finish_method_outcome(
    ctx_ref: &mut ExecCtx,
    caller_depth: usize,
    outcome: Result<crate::exec::method_args::MethodOutcome, crate::error::RuntimeError>,
    out: *mut usize,
) -> usize {
    let handoff = match outcome {
        Ok(crate::exec::method_args::MethodOutcome::Value(v)) => Handoff::Ran(Ok(v)),
        Ok(crate::exec::method_args::MethodOutcome::FramePushed) => unsafe {
            hand_off(ctx_ref, caller_depth, out)
        },
        Err(e) => Handoff::Ran(Err(e)),
    };
    if let Handoff::Ran(Err(_)) = handoff {
        while ctx_ref.frames.len() > caller_depth {
            let f = ctx_ref.frames.pop().unwrap();
            ctx_ref.close_upvalues_in(f.base);
        }
    }
    unsafe { settle(ctx_ref, handoff) }
}
unsafe fn fallback_method_call(
    ctx_ref: &mut ExecCtx,
    caller_depth: usize,
    frame_idx: usize,
    closure_ref: &crate::closure::VmClosure,
    this_val: VmValue,
    name_idx: usize,
    cs: usize,
    args: crate::exec::method_args::MethodArgs<'_>,
    out: *mut usize,
) -> usize {
    let outcome = ctx_ref.call_method(this_val, name_idx, cs, args, frame_idx, closure_ref);
    unsafe { finish_method_outcome(ctx_ref, caller_depth, outcome, out) }
}

#[vn_macros::jit_slow(field = "jit_call_method_window")]
pub(crate) extern "C" fn jit_call_method_window(
    ctx: *mut ExecCtx,
    name_idx: usize,
    cs: usize,
    window: *const VmValue,
    total: usize,
    out: *mut usize,
) -> usize {
    unsafe {
        let ctx_ref = &mut *ctx;
        let caller_depth = ctx_ref.frames.len();
        let frame_idx = caller_depth - 1;
        let closure_ref = ctx_ref.frames[frame_idx].closure().clone();
        let window = std::slice::from_raw_parts(window, total);
        let args = crate::exec::method_args::MethodArgs::Boxed(&window[1..]);
        let outcome = ctx_ref.call_method(window[0], name_idx, cs, args, frame_idx, &closure_ref);
        finish_method_outcome(ctx_ref, caller_depth, outcome, out)
    }
}

#[vn_macros::jit_slow(field = "jit_invoke_slot_window")]
pub(crate) extern "C" fn jit_invoke_slot_window(
    ctx: *mut ExecCtx,
    recv_tag: u64,
    recv_payload: u64,
    slot: u16,
    cs: usize,
    window: *const VmValue,
    total: usize,
    out: *mut usize,
) -> usize {
    unsafe {
        let ctx_ref = &mut *ctx;
        let caller_depth = ctx_ref.frames.len();
        let frame_idx = caller_depth - 1;
        let closure_ref = ctx_ref.frames[frame_idx].closure().clone();
        let window = std::slice::from_raw_parts(window, total);
        let args = crate::exec::method_args::MethodArgs::Boxed(&window[1..]);
        let outcome = ctx_ref.invoke_slot_slow(
            VmValue::from_raw_parts(recv_tag, recv_payload),
            slot as usize,
            cs,
            args,
            frame_idx,
            &closure_ref,
        );
        finish_method_outcome(ctx_ref, caller_depth, outcome, out)
    }
}

#[vn_macros::jit_slow(field = "jit_interface_invoke_window")]
pub(crate) extern "C" fn jit_interface_invoke_window(
    ctx: *mut ExecCtx,
    recv_tag: u64,
    recv_payload: u64,
    selector: u64,
    cs: usize,
    window: *const VmValue,
    total: usize,
    out: *mut usize,
) -> usize {
    unsafe {
        let ctx_ref = &mut *ctx;
        let caller_depth = ctx_ref.frames.len();
        let frame_idx = caller_depth - 1;
        let closure_ref = ctx_ref.frames[frame_idx].closure().clone();
        let window = std::slice::from_raw_parts(window, total);
        let args = crate::exec::method_args::MethodArgs::Boxed(&window[1..]);
        let outcome = ctx_ref.invoke_interface_slow(
            VmValue::from_raw_parts(recv_tag, recv_payload),
            selector as u32,
            cs,
            args,
            frame_idx,
            &closure_ref,
        );
        finish_method_outcome(ctx_ref, caller_depth, outcome, out)
    }
}

#[vn_macros::jit_slow(field = "jit_super_invoke_slot_window")]
pub(crate) extern "C" fn jit_super_invoke_slot_window(
    ctx: *mut ExecCtx,
    slot: u16,
    window: *const VmValue,
    total: usize,
    out: *mut usize,
) -> usize {
    unsafe {
        let ctx_ref = &mut *ctx;
        let caller_depth = ctx_ref.frames.len();
        let frame_idx = caller_depth - 1;
        let window = std::slice::from_raw_parts(window, total);
        let args = crate::exec::method_args::MethodArgs::Boxed(&window[1..]);
        let outcome = ctx_ref.invoke_super_slot_slow(window[0], slot as usize, args, frame_idx);
        finish_method_outcome(ctx_ref, caller_depth, outcome, out)
    }
}
