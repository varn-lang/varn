use crate::error::{FrameInfo, RuntimeError, StackTrace, TRACE_INNER, TRACE_OUTER};
use crate::frame::{CallFrame, TryHandler};
use crate::heap::{Heap, HeapObj, HeapStr};
use crate::value::VmValue;
use std::sync::Arc;
use vn_core::RuntimeKind;

pub fn push_try(handlers: &mut Vec<TryHandler>, catch_ip: usize, frame_depth: usize, err_reg: u8) {
    handlers.push(TryHandler {
        catch_ip,
        frame_depth,
        err_reg,
    });
}

pub fn pop_try(handlers: &mut Vec<TryHandler>) {
    handlers.pop();
}

pub(crate) fn collect_frames(frames: &[CallFrame]) -> Arc<StackTrace> {
    let chain = |frame: &CallFrame, out: &mut Vec<FrameInfo>| {
        frame_chain(&frame.closure().proto, frame.ip, out);
    };
    let mut high = frames.len();
    let mut inner = Vec::with_capacity(high.min(TRACE_INNER));
    while high > 0 && inner.len() < TRACE_INNER {
        high -= 1;
        chain(&frames[high], &mut inner);
    }
    let mut outermost: Vec<Vec<FrameInfo>> = Vec::new();
    let mut kept = 0;
    let mut low = 0;
    while low < high && kept < TRACE_OUTER {
        let mut calls = Vec::new();
        chain(&frames[low], &mut calls);
        kept += calls.len();
        outermost.push(calls);
        low += 1;
    }
    Arc::new(StackTrace {
        inner,
        omitted: high - low,
        outer: outermost.into_iter().rev().flatten().collect(),
    })
}

pub(crate) fn frame_chain(proto: &vn_types::FunctionProto, ip: usize, out: &mut Vec<FrameInfo>) {
    let function_name = || {
        proto
            .name
            .as_ref()
            .map_or_else(|| Arc::from("<anonymous>"), Arc::clone)
    };
    let at = ip.saturating_sub(1);
    let mut scope = proto.chunk.lines.get_scope(at);
    let mut line = proto.chunk.lines.get_line(at).max(1);
    loop {
        let enclosing = if scope == 0 {
            None
        } else {
            proto.chunk.inline_scopes.get(scope as usize - 1)
        };
        out.push(FrameInfo {
            fn_name: enclosing.map_or_else(function_name, |s| Arc::clone(&s.function)),
            file: Arc::clone(&proto.chunk.source_file),
            line,
        });
        let Some(enclosing) = enclosing else { break };
        line = enclosing.call_line.max(1);
        scope = enclosing.parent;
    }
}

struct ThrownParts {
    class: String,
    message: String,
    cause: Option<VmValue>,
    stack: Option<VmValue>,
}

fn describe_thrown(val: VmValue, heap: &Heap) -> ThrownParts {
    let plain = |message: String| ThrownParts {
        class: vn_core::RuntimeErrorKind::Error.name().to_owned(),
        message,
        cause: None,
        stack: None,
    };
    if !val.is_heap() {
        return plain(heap.str_repr(val));
    }
    if let Some(inst) = heap.instance(val.as_heap())
        && let Some(cls) = vn_types::ClassObj::find_by_id(inst.class_id)
    {
        let layout = cls.layout();
        let field = |key: vn_core::MemberKey| {
            layout
                .get_field(key.name())
                .and_then(|f| inst.read_field(f))
        };
        return ThrownParts {
            class: cls.name.to_string(),
            message: field(vn_core::MemberKey::Message)
                .map(|nv| heap.str_repr(nv))
                .unwrap_or_default(),
            cause: field(vn_core::MemberKey::Cause).filter(|c| !c.is_null()),
            stack: field(vn_core::MemberKey::Stack),
        };
    }
    if let Some(HeapObj::Object(obj_ref)) = heap.get(val.as_heap()) {
        let obj = obj_ref.borrow();
        let message = obj
            .get_field(vn_core::MemberKey::Message.name())
            .map(|nv| heap.str_repr(nv));
        let stack = obj.get_field(vn_core::MemberKey::Stack.name());
        let named = obj
            .get_field(vn_core::MemberKey::Name.name())
            .map(|nv| heap.str_repr(nv))
            .filter(|name| !name.is_empty() && name != RuntimeKind::Null.name());
        return match (message, named) {
            (Some(message), Some(class)) => ThrownParts {
                class,
                message,
                cause: None,
                stack,
            },
            (Some(message), None) => plain(message),
            (None, _) => plain("[object Object]".to_owned()),
        };
    }
    plain(heap.str_repr(val))
}

fn parse_frame(line: &str) -> Option<FrameInfo> {
    let rest = line.strip_prefix("at ")?;
    let (name, location) = rest.split_once(" (")?;
    let location = location.strip_suffix(')')?;
    let (file, line_no) = location.rsplit_once(':')?;
    Some(FrameInfo {
        fn_name: Arc::from(name),
        file: Arc::from(file),
        line: line_no.parse().ok()?,
    })
}

fn parse_stack(text: &str) -> Arc<StackTrace> {
    let mut trace = StackTrace::default();
    for line in text.lines().map(str::trim) {
        if let Some(count) = StackTrace::omission_count(line) {
            trace.omitted = count;
        } else if let Some(frame) = parse_frame(line) {
            if trace.omitted == 0 {
                trace.inner.push(frame);
            } else {
                trace.outer.push(frame);
            }
        }
    }
    Arc::new(trace)
}

pub(crate) fn stamp_thrown(heap: &mut Heap, val: VmValue, frames: &[CallFrame]) {
    stamp_stack(heap, val, || collect_frames(frames));
}

fn trace_text(heap: &mut crate::heap::HeapInner, calls: Arc<StackTrace>) -> VmValue {
    if calls.is_empty() {
        return VmValue::from_sso_bits(0, 0);
    }
    heap.alloc_str_view(HeapStr::trace(calls))
}

fn stamp_stack(heap: &mut Heap, val: VmValue, calls: impl FnOnce() -> Arc<StackTrace>) {
    if !val.is_heap() {
        return;
    }
    let Some(class_id) = heap.instance(val.as_heap()).map(|inst| inst.class_id) else {
        return;
    };
    let Some(cls) = vn_types::ClassObj::find_by_id(class_id) else {
        return;
    };
    let layout = cls.layout();
    let Some(field) = layout.get_field(vn_core::MemberKey::Stack.name()) else {
        return;
    };
    let unset = heap
        .instance(val.as_heap())
        .and_then(|inst| inst.read_field(field))
        .is_none_or(|current| current.is_sso() && current.sso_len() == 0);
    if !unset {
        return;
    }
    let text = trace_text(heap, calls());
    heap.store_field(val.as_heap(), field, text);
}

const MAX_CAUSE_DEPTH: usize = 8;

pub fn build_thrown_error(val: VmValue, heap: &Heap, frames: &[CallFrame]) -> RuntimeError {
    build_thrown_chain(val, heap, collect_frames(frames), MAX_CAUSE_DEPTH)
}

fn build_thrown_chain(
    val: VmValue,
    heap: &Heap,
    trace: Arc<StackTrace>,
    remaining: usize,
) -> RuntimeError {
    let parts = describe_thrown(val, heap);
    let trace = if trace.is_empty() {
        parts
            .stack
            .map(|stack| parse_stack(&heap.str_repr(stack)))
            .unwrap_or_default()
    } else {
        trace
    };
    let cause = parts.cause.filter(|_| remaining > 0).map(|inner| {
        Box::new(build_thrown_chain(
            inner,
            heap,
            Arc::default(),
            remaining - 1,
        ))
    });
    RuntimeError {
        class: parts.class,
        message: parts.message,
        trace,
        cause,
        thrown: Some(val),
        kind: vn_core::RuntimeErrorKind::Error,
        std: None,
    }
}

pub(crate) fn trace_self_calls(ctx: &mut crate::exec::ExecCtx) {
    let proto = unsafe { &(*ctx.jit.self_closure).proto };
    let mut raised = Vec::new();
    frame_chain(proto, ctx.jit.raised_ip, &mut raised);
    let mut callers = Vec::with_capacity(ctx.jit.unwound.len());
    for ip in ctx.jit.unwound.drain(..) {
        frame_chain(proto, ip, &mut callers);
    }
    let Some(mut error) = ctx.jit.panic_obj.take() else {
        return;
    };
    error.trace = Arc::new(error.trace.with_calls_at(raised.len(), callers));
    ctx.jit.native_result = thrown_value_for(&error, ctx);
    ctx.jit.panic_error = Some(ctx.jit.native_result);
    ctx.jit.panic_obj = Some(error);
}

pub(crate) fn thrown_value_for(err: &RuntimeError, ctx: &mut crate::exec::ExecCtx) -> VmValue {
    if let Some(v) = err.thrown {
        return v;
    }
    let std_class = err
        .std
        .as_ref()
        .filter(|info| ctx.std_error_class(info.class).is_some());
    error_value(&mut ctx.heap, err, std_class.map(|info| &**info))
}

fn error_value(
    heap: &mut crate::heap::HeapInner,
    err: &RuntimeError,
    std_class: Option<&vn_types::StdErrorInfo>,
) -> VmValue {
    let msg = heap.alloc_str_dynamic(&err.message);
    let class_name = std_class
        .map(|info| info.class.name())
        .unwrap_or_else(|| err.kind.name());
    let Some(cls) = heap.get_intrinsic_class(class_name) else {
        return msg;
    };
    let raised_as = err
        .std
        .as_ref()
        .map_or(class_name, |info| info.class.name());
    let name = heap.alloc_str_dynamic(raised_as);
    let stack = trace_text(heap, Arc::clone(&err.trace));
    let err_obj = VmValue::from_heap(heap.alloc_instance(&cls).0);
    let layout = cls.layout();
    let mut entries = vec![
        (vn_core::MemberKey::Message.name(), msg),
        (vn_core::MemberKey::Name.name(), name),
        (vn_core::MemberKey::Stack.name(), stack),
    ];
    if let Some(info) = std_class {
        let code = heap.alloc_str_dynamic(info.class.code());
        entries.push((vn_core::ErrorField::Code.name(), code));
        for (field, value) in &info.fields {
            let value = match value {
                vn_types::ErrorValue::Str(text) => heap.alloc_str_dynamic(text),
                vn_types::ErrorValue::Int(n) => VmValue::from_int(*n),
            };
            entries.push((field.name(), value));
        }
    }
    for (key, value) in entries {
        if let Some(f) = layout.get_field(key) {
            heap.store_field(err_obj.as_heap(), f, value);
        }
    }
    err_obj
}

pub(crate) fn dispatch_to_handler(
    ctx: &mut crate::exec::ExecCtx,
    thrown_val: VmValue,
    depth: usize,
) -> bool {
    if let Some(handler) = ctx.try_handlers.pop_if(|h| h.frame_depth > depth) {
        if crate::exec::frame_ctrl::unwind_to_handler(ctx, handler, thrown_val).is_err() {
            return false;
        }
        return true;
    }

    while ctx.frames.len() > depth {
        let cur_ip = ctx.frames.last().unwrap().ip as u32;
        let proto = &ctx.frames.last().unwrap().closure().proto;
        let hit = proto
            .exception_table
            .iter()
            .find(|r| cur_ip >= r.try_start_ip && cur_ip <= r.try_end_ip)
            .map(|r| (r.catch_ip as usize, r.err_reg as usize));
        let Some((catch_ip, err_reg)) = hit else {
            let popped = ctx.frames.pop().unwrap();
            ctx.drop_frame_storage(popped.base);
            if popped.awaited && ctx.frames.len() > depth {
                ctx.reject_awaiter(thrown_val);
                return true;
            }
            continue;
        };
        let f2 = ctx.frames.len() - 1;
        let b2 = ctx.frames[f2].base;
        if ctx.stack.unbox_into_reg(b2, err_reg, thrown_val).is_err() {
            return false;
        }
        ctx.frames[f2].ip = catch_ip;
        return true;
    }
    false
}

fn announce_throw(ctx: &mut crate::exec::ExecCtx, err: &RuntimeError) {
    let wanted = ctx
        .debug
        .as_ref()
        .is_some_and(|shared| shared.borrow().break_on_throw);
    if wanted {
        let description = format!("{}: {}", err.class, err.message);
        ctx.pause_debugger(crate::debug::StopReason::Exception(description));
    }
}

pub fn raise(
    ctx: &mut crate::exec::ExecCtx,
    val: VmValue,
    depth: usize,
) -> Result<(), crate::error::RuntimeError> {
    let frames = collect_frames(ctx.frames.of_task());
    stamp_stack(&mut ctx.heap, val, || Arc::clone(&frames));
    let err = build_thrown_chain(val, &ctx.heap, frames, MAX_CAUSE_DEPTH);
    let thrown = err.thrown.unwrap_or(VmValue::null());
    announce_throw(ctx, &err);
    if dispatch_to_handler(ctx, thrown, depth) {
        Ok(())
    } else {
        Err(err)
    }
}

pub fn handle_runtime_error(
    ctx: &mut crate::exec::ctx::ExecCtx,
    mut err: RuntimeError,
    depth: usize,
) -> crate::error::VmResult<()> {
    let first_sight = err.trace.is_empty();
    if first_sight {
        err.trace = collect_frames(ctx.frames.of_task());
    }
    let thrown = thrown_value_for(&err, ctx);
    if first_sight {
        announce_throw(ctx, &err);
    }
    if dispatch_to_handler(ctx, thrown, depth) {
        Ok(())
    } else {
        Err(err)
    }
}
