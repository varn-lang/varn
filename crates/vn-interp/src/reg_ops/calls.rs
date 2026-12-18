use std::rc::Rc;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::value::VmValue;

pub(crate) fn exec_call_reg(
    cx: &mut ExecCtx,
    callee: VmValue,
    base: usize,
    arg_start: usize,
    arg_count: usize,
    dest: usize,
    frame_idx: usize,
) -> VmResult<bool> {
    let mut pending_receiver: Option<VmValue> = None;
    if callee.is_heap() {
        let heap_idx = callee.as_heap();
        if let Some(vn_vm::heap::HeapObj::VmClosure(nc)) = cx.heap.get(heap_idx)
            && !nc.proto.is_generator
            && !nc.proto.is_async
        {
            let arity = nc.proto.arity;
            if !nc.proto.has_rest && arg_count <= arity {
                let nc = nc.clone();
                if cx.profile.hotspots.is_some() {
                    let fn_name = nc.proto.name.as_deref().unwrap_or("<anon>");
                    let is_jit = nc.jit_fn().is_some();
                    cx.record_hotspot_fn(fn_name, is_jit);
                }
                if cx.call_depth() >= vn_vm::frame::MAX_CALL_DEPTH {
                    return Err(vn_vm::frame::call_depth_exceeded());
                }

                let alloc = cx.push_call_frame(&nc.proto, base, arg_start, arg_count)?;
                let mut frame = vn_vm::frame::CallFrame::new_owned(nc, alloc);
                frame.return_reg = dest as u16;
                cx.record_call_vm_fast();
                cx.frames.push(frame);
                return Ok(true);
            }
        }

        let mut bound_method = None;
        if let Some(vn_vm::heap::HeapObj::BoundMethod(bm)) = cx.heap.get(heap_idx) {
            bound_method = Some((**bm).clone());
        }

        if let Some(bm) = bound_method {
            let receiver = bm.receiver;
            match &bm.target {
                vn_types::value::BoundMethodTarget::Native {
                    func, name, mask, ..
                } => {
                    let f = *func;
                    let mask = *mask;
                    cx.record_call_native(f, Some(name));
                    let result = if arg_count <= 16 {
                        let mut buf = [VmValue::null(); 16];
                        cx.stack
                            .box_range_into(base, arg_start, &mut buf[..arg_count]);
                        buf[0] = receiver;
                        cx.invoke_native(f, mask, &buf[..arg_count.max(1)])
                    } else {
                        let args = cx.stack.box_range(base, arg_start, arg_count);
                        let mut args = args;
                        if !args.is_empty() {
                            args[0] = receiver;
                        } else {
                            args.push(receiver);
                        }
                        cx.invoke_native(f, mask, &args)
                    }
                    .map_err(vn_vm::error::RuntimeError::from)?;
                    cx.store_call_result(frame_idx, dest, result)?;
                    return Ok(false);
                }
                vn_types::value::BoundMethodTarget::Vm {
                    closure: method_closure,
                    owner_class,
                } => {
                    if let Some(nc) = cx.heap.closure_of(*method_closure).cloned() {
                        let nc = &nc;
                        let arity = nc.proto.arity;
                        if !nc.proto.is_generator
                            && !nc.proto.is_async
                            && !nc.proto.has_rest
                            && (arg_count == arity || arg_count == arity - 1)
                        {
                            let nc = nc.clone();
                            let owner = owner_class.clone();
                            if cx.call_depth() >= vn_vm::frame::MAX_CALL_DEPTH {
                                return Err(vn_vm::frame::call_depth_exceeded());
                            }

                            let first_arg = if arg_count == arity { 1 } else { 0 };
                            let alloc = cx.push_call_frame_with_this(
                                &nc.proto,
                                receiver,
                                vn_vm::exec::method_args::MethodArgs::Regs {
                                    base,
                                    start: arg_start + first_arg,
                                    count: arg_count - first_arg,
                                },
                            )?;
                            let mut frame = vn_vm::frame::CallFrame::new_owned(nc, alloc);
                            frame.return_reg = dest as u16;
                            frame.current_class = owner;
                            cx.record_call_vm_fast();
                            cx.frames.push(frame);
                            return Ok(true);
                        }
                    }
                }
            }

            pending_receiver = Some(receiver);
        } else {
            match cx.heap.get(callee.as_heap()) {
                Some(vn_vm::heap::HeapObj::NativeFn(f, name, mask)) => {
                    let f = *f;
                    let mask = *mask;
                    let name_str = *name;
                    cx.record_call_native(f, Some(name_str));
                    let result = if arg_count <= 16 {
                        let mut buf = [VmValue::null(); 16];
                        cx.stack
                            .box_range_into(base, arg_start, &mut buf[..arg_count]);
                        let slice = if arg_count > 1 {
                            &buf[1..arg_count]
                        } else {
                            &buf[..0]
                        };
                        cx.invoke_native(f, mask, slice)
                    } else {
                        let args = cx.stack.box_range(base, arg_start, arg_count);
                        let slice = if args.len() > 1 { &args[1..] } else { &[] };
                        cx.invoke_native(f, mask, slice)
                    }
                    .map_err(vn_vm::error::RuntimeError::from)?;
                    cx.store_call_result(frame_idx, dest, result)?;
                    return Ok(false);
                }
                Some(vn_vm::heap::HeapObj::VmClosure(nc))
                    if !nc.proto.is_generator && !nc.proto.is_async =>
                {
                    let arity = nc.proto.arity;

                    if !nc.proto.has_rest && arg_count <= arity {
                        let nc = nc.clone();
                        if cx.profile.hotspots.is_some() {
                            let fn_name = nc.proto.name.as_deref().unwrap_or("<anon>");
                            let is_jit = nc.jit_fn().is_some();
                            cx.record_hotspot_fn(fn_name, is_jit);
                        }
                        if cx.call_depth() >= vn_vm::frame::MAX_CALL_DEPTH {
                            return Err(vn_vm::frame::call_depth_exceeded());
                        }
                        let alloc = cx.push_call_frame(&nc.proto, base, arg_start, arg_count)?;
                        let mut frame = vn_vm::frame::CallFrame::new_owned(nc, alloc);
                        frame.return_reg = dest as u16;
                        cx.record_call_vm_fast();
                        cx.frames.push(frame);
                        return Ok(true);
                    } else if nc.proto.has_rest && arg_count <= arity {
                        let nc = nc.clone();
                        let fn_name2 = nc.proto.name.as_deref().unwrap_or("<anon>").to_owned();
                        let is_jit2 = nc.jit_fn().is_some();
                        cx.record_hotspot_fn(&fn_name2, is_jit2);
                        if cx.call_depth() >= vn_vm::frame::MAX_CALL_DEPTH {
                            return Err(vn_vm::frame::call_depth_exceeded());
                        }
                        let alloc = cx.stack.push_frame(&nc.proto);
                        let rest_idx = nc.proto.rest_register();
                        let mut arg_count = arg_count;
                        let mut token = VmValue::null();
                        if nc.proto.type_args && arg_count > 1 {
                            let last = cx.stack.box_reg(base, arg_start + arg_count - 1);
                            if last.token_type().is_some() {
                                token = last;
                                arg_count -= 1;
                            }
                        }
                        let regular_count = arg_count.min(rest_idx);
                        let mut failed: Option<vn_vm::error::RuntimeError> = None;
                        for i in 0..regular_count {
                            if let Err(e) = cx.stack.mov_cross(alloc, i, base, arg_start + i) {
                                failed = Some(e);
                                break;
                            }
                        }
                        if failed.is_none() {
                            for i in regular_count..rest_idx {
                                if let Err(e) = cx.stack.unbox_into_reg(alloc, i, VmValue::null()) {
                                    failed = Some(e);
                                    break;
                                }
                            }
                        }
                        if failed.is_none() {
                            let passed: Vec<VmValue> = if arg_count > rest_idx {
                                (rest_idx..arg_count)
                                    .map(|i| cx.stack.box_reg(base, arg_start + i))
                                    .collect()
                            } else {
                                vec![]
                            };
                            let rest_items: Vec<VmValue> = passed
                                .into_iter()
                                .filter(|v| v.token_type().is_none())
                                .collect();
                            let rest_nv = cx.heap.alloc_array_repr(
                                false,
                                vn_types::vm_value::ArrayRepr::boxed(rest_items),
                            );
                            if let Err(e) = cx.stack.unbox_into_reg(alloc, rest_idx, rest_nv) {
                                failed = Some(e);
                            }
                            if failed.is_none()
                                && let Some(register) = nc.proto.type_args_register()
                                && let Err(e) = cx.stack.unbox_into_reg(alloc, register, token)
                            {
                                failed = Some(e);
                            }
                        }
                        if let Some(e) = failed {
                            cx.stack.pop_frame();
                            return Err(e);
                        }
                        let mut frame = vn_vm::frame::CallFrame::new_owned(nc, alloc);
                        frame.return_reg = dest as u16;
                        cx.record_call_vm_fast();
                        cx.frames.push(frame);
                        return Ok(true);
                    }
                }
                Some(
                    vn_vm::heap::HeapObj::Str(_)
                    | vn_vm::heap::HeapObj::Array(_)
                    | vn_vm::heap::HeapObj::Tuple(_)
                    | vn_vm::heap::HeapObj::Object(_)
                    | vn_vm::heap::HeapObj::Buffer(_)
                    | vn_vm::heap::HeapObj::Module(_)
                    | vn_vm::heap::HeapObj::FrozenModule(_)
                    | vn_vm::heap::HeapObj::VmClosure(_)
                    | vn_vm::heap::HeapObj::Class(_)
                    | vn_vm::heap::HeapObj::BoundMethod(_)
                    | vn_vm::heap::HeapObj::Map(_)
                    | vn_vm::heap::HeapObj::Set(_)
                    | vn_vm::heap::HeapObj::Task(_)
                    | vn_vm::heap::HeapObj::TaskHandle(_)
                    | vn_vm::heap::HeapObj::Range(_)
                    | vn_vm::heap::HeapObj::EnumVariant(_)
                    | vn_vm::heap::HeapObj::BigInt(_)
                    | vn_vm::heap::HeapObj::Decimal(_)
                    | vn_vm::heap::HeapObj::Generator(_)
                    | vn_vm::heap::HeapObj::Spread(_)
                    | vn_vm::heap::HeapObj::Upvalue(_),
                )
                | None => {}
            }
        }
    }

    cx.stage.clear();
    for i in 0..arg_count {
        cx.stage.push(cx.stack.box_reg(base, arg_start + i));
    }
    if let Some(recv) = pending_receiver {
        if cx.stage.is_empty() {
            cx.stage.push(recv);
        } else {
            cx.stage[0] = recv;
        }
    }

    let prepared = cx.prepare_call(callee, arg_count)?;
    cx.dispatch_prepared_call(prepared)?;

    if cx.frames.len() > frame_idx + 1 {
        cx.frames.last_mut().unwrap().return_reg = dest as u16;
        return Ok(true);
    }

    let result = cx.stage_pop();
    cx.store_call_result(frame_idx, dest, result)?;
    Ok(false)
}

pub(crate) fn exec_call_self(
    cx: &mut ExecCtx,
    base: usize,
    arg_start: usize,
    arg_count: usize,
    dest: usize,
    frame_idx: usize,
) -> VmResult<bool> {
    let closure_rc = cx.frames[frame_idx].clone_closure();
    let closure_ref = &closure_rc;

    let callee = cx.heap.alloc_vm_closure(Rc::clone(&closure_rc));

    let arity = closure_ref.proto.arity;

    if !closure_ref.proto.has_rest && arg_count <= arity {
        if cx.profile.hotspots.is_some() {
            let fn_name = closure_ref.proto.name.as_deref().unwrap_or("<anon>");
            let is_jit = closure_ref.jit_fn().is_some();
            cx.record_hotspot_fn(fn_name, is_jit);
        }
        if cx.call_depth() >= vn_vm::frame::MAX_CALL_DEPTH {
            return Err(vn_vm::frame::call_depth_exceeded());
        }
        let alloc = cx.push_self_call_frame(&closure_ref.proto, base, arg_start, arg_count)?;
        let mut frame = vn_vm::frame::CallFrame::new_owned(Rc::clone(&closure_rc), alloc);
        frame.return_reg = dest as u16;
        cx.record_call_vm_fast();
        cx.frames.push(frame);
        return Ok(true);
    } else if closure_ref.proto.has_rest && arg_count <= arity {
        let fn_name2 = closure_ref
            .proto
            .name
            .as_deref()
            .unwrap_or("<anon>")
            .to_owned();
        let is_jit2 = closure_ref.jit_fn().is_some();
        cx.record_hotspot_fn(&fn_name2, is_jit2);
        if cx.call_depth() >= vn_vm::frame::MAX_CALL_DEPTH {
            return Err(vn_vm::frame::call_depth_exceeded());
        }
        let alloc = cx.stack.push_frame(&closure_ref.proto);
        let rest_idx = closure_ref.proto.rest_register();
        let mut arg_count = arg_count;
        let mut token = VmValue::null();
        if closure_ref.proto.type_args && arg_count > 1 {
            let last = cx.stack.box_reg(base, arg_start + arg_count - 1);
            if last.token_type().is_some() {
                token = last;
                arg_count -= 1;
            }
        }
        let regular_count = arg_count.min(rest_idx);
        let mut failed: Option<vn_vm::error::RuntimeError> = None;
        for i in 1..regular_count {
            if let Err(e) = cx.stack.mov_cross(alloc, i, base, arg_start + i) {
                failed = Some(e);
                break;
            }
        }
        if failed.is_none() {
            for i in regular_count.max(1)..rest_idx {
                if let Err(e) = cx.stack.unbox_into_reg(alloc, i, VmValue::null()) {
                    failed = Some(e);
                    break;
                }
            }
        }
        if failed.is_none() {
            let passed: Vec<VmValue> = if arg_count > rest_idx {
                (rest_idx..arg_count)
                    .map(|i| match i {
                        0 => VmValue::null(),
                        _ => cx.stack.box_reg(base, arg_start + i),
                    })
                    .collect()
            } else {
                vec![]
            };
            let rest_items: Vec<VmValue> = passed
                .into_iter()
                .filter(|v| v.token_type().is_none())
                .collect();
            let rest_nv = cx
                .heap
                .alloc_array_repr(false, vn_types::vm_value::ArrayRepr::boxed(rest_items));
            if let Err(e) = cx.stack.unbox_into_reg(alloc, rest_idx, rest_nv) {
                failed = Some(e);
            }
            if failed.is_none()
                && let Some(register) = closure_ref.proto.type_args_register()
                && let Err(e) = cx.stack.unbox_into_reg(alloc, register, token)
            {
                failed = Some(e);
            }
        }
        if let Some(e) = failed {
            cx.stack.pop_frame();
            return Err(e);
        }
        let mut frame = vn_vm::frame::CallFrame::new_owned(Rc::clone(&closure_rc), alloc);
        frame.return_reg = dest as u16;
        cx.record_call_vm_fast();
        cx.frames.push(frame);
        return Ok(true);
    }

    cx.stage.clear();
    cx.stage.push(callee);
    for i in 0..arg_count {
        let arg = match i {
            0 => VmValue::null(),
            _ => cx.stack.box_reg(base, arg_start + i),
        };
        cx.stage.push(arg);
    }
    let prepared = cx.prepare_call(callee, arg_count)?;
    cx.dispatch_prepared_call(prepared)?;
    if cx.frames.len() > frame_idx + 1 {
        cx.frames.last_mut().unwrap().return_reg = dest as u16;
        return Ok(true);
    }
    let result = cx.stage_pop();
    cx.store_call_result(frame_idx, dest, result)?;
    Ok(false)
}
