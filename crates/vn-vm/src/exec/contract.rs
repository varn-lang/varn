use super::contract_natives::{
    verify_call_native, verify_method_native, verify_method_spread_native, verify_spread_native,
    verify_super_native, verify_super_spread_native,
};
use crate::closure::VmClosure;
use crate::exec::advanced::held_name;
use crate::exec::conform::{fit, mismatch};
use crate::exec::ctx::ExecCtx;
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;
use std::rc::Rc;
use vn_core::TypeDesc;
use vn_types::value::BoundMethodTarget;
use vn_types::{Boundary, ClassObj, NativeCallee, NativeCtx, NativeError, NativeFnResult};
mod boundary;

macro_rules! runtime_native {
    ($body:path) => {
        NativeCallee {
            func: vn_types::native_fn!($body),
            mask: 0,
        }
    };
}

static RUNTIME_OPS: [(vn_core::runtime_ops::RuntimeOp, NativeCallee);
    vn_core::runtime_ops::RuntimeOp::COUNT] = [
    (
        vn_core::runtime_ops::RuntimeOp::Conform,
        runtime_native!(crate::exec::conform::conform_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::Decode,
        runtime_native!(crate::exec::conform::decode_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::DecodeIn,
        runtime_native!(crate::exec::conform::decode_in_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifyCall,
        runtime_native!(verify_call_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifySpread,
        runtime_native!(verify_spread_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifyMethod,
        runtime_native!(verify_method_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifyMethodSpread,
        runtime_native!(verify_method_spread_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifySuper,
        runtime_native!(verify_super_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifySuperSpread,
        runtime_native!(verify_super_spread_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::StrIndex,
        runtime_native!(str_index_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::StrStep,
        runtime_native!(str_step_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::CharOf,
        runtime_native!(char_of_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::Inherited,
        runtime_native!(inherited_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::ParseTyped,
        runtime_native!(crate::exec::conform::parse_typed_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::Meta,
        runtime_native!(meta_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::Copy,
        runtime_native!(copy_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::Parallel,
        runtime_native!(parallel_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::ParallelEntry,
        runtime_native!(parallel_entry_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::AdoptElements,
        runtime_native!(adopt_elements_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::Fits,
        runtime_native!(crate::exec::conform::fits_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::FitsIn,
        runtime_native!(crate::exec::conform::fits_in_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::Reify,
        runtime_native!(crate::exec::conform::reify_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::ReifyIn,
        runtime_native!(crate::exec::conform::reify_in_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::Stamp,
        runtime_native!(crate::exec::conform::stamp_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::TypeArgs,
        runtime_native!(crate::exec::conform::type_args_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::MergeTypeArgs,
        runtime_native!(crate::exec::conform::merge_type_args_native),
    ),
    (
        vn_core::runtime_ops::RuntimeOp::ParseCsvTyped,
        runtime_native!(crate::exec::conform::parse_csv_typed_native),
    ),
];

fn adopt_elements_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [array, storage] = args else {
        return Err(NativeError::type_error(
            "adopt-elements: expected an array and its element storage",
        ));
    };
    let bits = u8::try_from(ctx.as_int(*storage)).ok();
    if let Some(storage) = bits.and_then(vn_core::ArrayStorage::from_bits) {
        ctx.array_repack(*array, storage);
    }
    Ok(*array)
}

fn parallel_entry_native(ctx: &mut dyn NativeCtx, _args: &[VmValue]) -> NativeFnResult {
    Ok(VmValue::from_bool(ctx.take_worker_entry()))
}

fn parallel_failure(ctx: &mut dyn NativeCtx, message: String) -> NativeFnResult {
    let error =
        vn_types::value::SendValue::error_value(ctx, vn_core::StdErrorClass::Std.name(), &message);
    Ok(ctx.task_rejected(error))
}

fn parallel_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [function, arguments] = args else {
        return Err(NativeError::type_error(
            "parallel: expected a function and its arguments",
        ));
    };
    let Some((module_path, export_name)) = ctx.get_function_location(*function) else {
        return parallel_failure(ctx, "parallel: the callee is not a function".to_string());
    };
    let exported = match ctx.load_module(&module_path) {
        Ok(module) => ctx.get_field(module, &export_name),
        Err(error) => {
            return parallel_failure(
                ctx,
                format!("parallel: failed to load module '{module_path}': {error}"),
            );
        }
    };
    if exported != Some(*function) {
        return parallel_failure(
            ctx,
            format!("parallel: '{export_name}' is not exported by module '{module_path}'"),
        );
    }
    let mut worker_args = Vec::new();
    for at in 0..ctx.array_len(*arguments) {
        if let Some(item) = ctx.array_get(*arguments, at) {
            match ctx.to_sendable(item) {
                Ok(sent) => worker_args.push(sent),
                Err(error) => {
                    return parallel_failure(ctx, format!("parallel: argument {at}: {error}"));
                }
            }
        }
    }
    match ctx.spawn_isolate(&module_path, &export_name, worker_args) {
        Ok(done) => Ok(ctx.task_from_host(done, vn_types::HostOpen::Plain)),
        Err(error) => parallel_failure(ctx, error),
    }
}

fn copy_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value] = args else {
        return Err(NativeError::type_error("copy: expected one value"));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.copy(*value).into_result(),
        None => Err(NativeError::type_error("copy: this context has no heap")),
    }
}

fn meta_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [target, key] = args else {
        return Ok(VmValue::null());
    };
    let index = ctx.as_int(*key);
    let Some(key) = vn_core::MetaKey::from_index(index) else {
        return Err(NativeError::type_error(format!(
            "meta: no meta property has index {index}"
        )));
    };
    match ctx.boundary_mut() {
        Some(boundary) => boundary.meta(*target, key),
        None => Err(NativeError::type_error("meta: this context has no heap")),
    }
}

fn inherited_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [home, receiver, name, accessor] = args else {
        return Ok(VmValue::null());
    };
    let name = ctx.str_repr(*name);
    let accessor = accessor.as_bool();
    match ctx.boundary_mut() {
        Some(boundary) => boundary.inherited(*home, *receiver, &name, accessor),
        None => Ok(VmValue::null()),
    }
}

fn str_step_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [text, offset] = args else {
        return Err(NativeError::type_error(
            "str-step: expected a text and a byte offset",
        ));
    };
    let offset = ctx.as_int(*offset) as usize;
    let step = vn_core::char_step::step_at(&ctx.str_repr_borrowed(*text), offset);
    Ok(VmValue::from_int(step))
}

fn char_of_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    args.first()
        .and_then(|&code| u32::try_from(ctx.as_int(code)).ok())
        .and_then(char::from_u32)
        .map(VmValue::from_char)
        .ok_or_else(|| NativeError::type_error("char-of: expected a code point"))
}

fn str_index_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [text, index] = args else {
        return Ok(VmValue::null());
    };
    let at = ctx.as_int(*index);
    let found = ctx.char_at(*text, at);
    if found.is_null() {
        return Err(vn_types::NativeError::rethrow(
            vn_core::RuntimeErrorKind::RangeError,
            format!(
                "index {at} is out of range for length {}",
                ctx.str_repr(*text).chars().count()
            ),
            None,
        ));
    }
    Ok(found)
}

pub fn native_op(op_id: u64) -> Option<&'static NativeCallee> {
    let runtime = usize::try_from(op_id)
        .ok()
        .and_then(|index| RUNTIME_OPS.get(index));
    match runtime {
        Some((_, callee)) => Some(callee),
        None => crate::native_provider::natives()
            .find_entry(op_id)
            .map(|entry| &entry.callee),
    }
}

pub(crate) fn class_method(ctx: &ExecCtx, class: VmValue, name: &str) -> VmValue {
    if class.is_heap()
        && let Some(HeapObj::Class(class)) = ctx.heap.get(class.as_heap())
    {
        return class.find_method(name).unwrap_or_else(VmValue::null);
    }
    VmValue::null()
}

fn target_closure(heap: &Heap, callee: VmValue) -> Option<&Rc<VmClosure>> {
    if let Some(closure) = heap.closure_of(callee) {
        return Some(closure);
    }
    if !callee.is_heap() {
        return None;
    }
    if let Some(HeapObj::BoundMethod(bound)) = heap.get(callee.as_heap()) {
        return match &bound.target {
            BoundMethodTarget::Vm { closure, .. } => heap.closure_of(*closure),
            BoundMethodTarget::Native { .. } => None,
        };
    }
    if let Some(HeapObj::Class(class)) = heap.get(callee.as_heap()) {
        return class.constructor().and_then(|ctor| heap.closure_of(ctor));
    }
    None
}

pub(crate) fn method_callee(ctx: &ExecCtx, recv: VmValue, name: &str) -> VmValue {
    if let Some(inst) = ctx.heap.instance_of(recv) {
        return ClassObj::find_by_id(inst.class_id)
            .and_then(|class| class.find_method(name))
            .unwrap_or_else(VmValue::null);
    }
    if recv.is_heap()
        && let Some(HeapObj::Class(class)) = ctx.heap.get(recv.as_heap())
    {
        return class.get_static(name).unwrap_or_else(VmValue::null);
    }
    NativeCtx::get_field(ctx, recv, name).unwrap_or_else(VmValue::null)
}

fn check_args(
    heap: &crate::heap::Heap,
    stack_floor: u64,
    args: &[VmValue],
    given: &[VmValue],
    fixed: &'static [TypeDesc],
    rest: Option<&'static TypeDesc>,
) -> Result<(), NativeError> {
    for (i, arg) in args.iter().enumerate() {
        let Some(expected) = fixed.get(i).or(rest) else {
            break;
        };
        let scalar_float = matches!(expected, TypeDesc::Num(vn_core::NumKind::Float(_)))
            || matches!(expected, TypeDesc::Nullable(inner) if matches!(**inner, TypeDesc::Num(vn_core::NumKind::Float(_))));
        if !(scalar_float && arg.is_int()) && fit(heap, stack_floor, *arg, expected).is_none() {
            return Err(mismatch(format!(
                "type mismatch: argument {} expected '{expected}', got '{}'",
                i + 1,
                held_name(given.get(i).copied().unwrap_or(*arg), heap)
            )));
        }
    }
    Ok(())
}

#[inline]
pub(crate) fn has_contract(ctx: &ExecCtx, callee: VmValue) -> bool {
    target_closure(&ctx.heap, callee).is_some_and(|closure| closure.proto.checks_params)
}

pub(crate) fn verify_call(
    ctx: &mut ExecCtx,
    callee: VmValue,
    args: &[VmValue],
) -> Result<(), NativeError> {
    let Some(closure) =
        target_closure(&ctx.heap, callee).filter(|closure| closure.proto.checks_params)
    else {
        return Ok(());
    };
    let proto = &closure.proto;
    let Some(contract) = &proto.param_contract else {
        return Ok(());
    };
    let Some(desc) = proto
        .param_types
        .get_or_init(|| crate::exec::conform::parse_descriptor(&contract.desc).ok())
    else {
        return Ok(());
    };
    let TypeDesc::Args { fixed, rest } = desc else {
        return Ok(());
    };
    check_args(
        &ctx.heap,
        ctx.jit.stack_floor,
        args,
        args,
        fixed,
        rest.as_deref(),
    )?;
    Ok(())
}
