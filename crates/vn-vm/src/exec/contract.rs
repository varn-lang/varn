use super::contract_natives::{
    verify_call_native, verify_method_native, verify_method_spread_native, verify_spread_native,
    verify_super_native, verify_super_spread_native,
};
use crate::closure::VmClosure;
use crate::exec::advanced::kind_of_val;
use crate::exec::conform::{fit, mismatch};
use crate::exec::ctx::ExecCtx;
use crate::heap::{Heap, HeapObj};
use crate::value::VmValue;
use std::rc::Rc;
use vn_core::TypeDesc;
use vn_types::chunk::ContractWitness;
use vn_types::value::BoundMethodTarget;
use vn_types::{Boundary, ClassObj, NativeCtx, NativeError, NativeFn, NativeFnResult};

const RUNTIME_OPS: [(vn_core::runtime_ops::RuntimeOp, NativeFn);
    vn_core::runtime_ops::RuntimeOp::COUNT] = [
    (
        vn_core::runtime_ops::RuntimeOp::Conform,
        crate::exec::conform::conform_native,
    ),
    (
        vn_core::runtime_ops::RuntimeOp::Decode,
        crate::exec::conform::decode_native,
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifyCall,
        verify_call_native,
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifySpread,
        verify_spread_native,
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifyMethod,
        verify_method_native,
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifyMethodSpread,
        verify_method_spread_native,
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifySuper,
        verify_super_native,
    ),
    (
        vn_core::runtime_ops::RuntimeOp::VerifySuperSpread,
        verify_super_spread_native,
    ),
    (vn_core::runtime_ops::RuntimeOp::StrIndex, str_index_native),
    (vn_core::runtime_ops::RuntimeOp::Inherited, inherited_native),
    (
        vn_core::runtime_ops::RuntimeOp::ParseTyped,
        crate::exec::conform::parse_typed_native,
    ),
    (vn_core::runtime_ops::RuntimeOp::Meta, meta_native),
    (vn_core::runtime_ops::RuntimeOp::Copy, copy_native),
    (vn_core::runtime_ops::RuntimeOp::Parallel, parallel_native),
    (
        vn_core::runtime_ops::RuntimeOp::ParallelEntry,
        parallel_entry_native,
    ),
    (
        vn_core::runtime_ops::RuntimeOp::AdoptElements,
        adopt_elements_native,
    ),
    (
        vn_core::runtime_ops::RuntimeOp::U64Binary,
        u64_binary_native,
    ),
    (
        vn_core::runtime_ops::RuntimeOp::FitsWidth,
        fits_width_native,
    ),
];

fn fits_width_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [value, width] = args else {
        return Err(NativeError::type_error(
            "fits-width: expected a value and a width",
        ));
    };
    let kind = vn_core::NumKind::of(&ctx.str_repr_borrowed(*width));
    let fits = kind.is_some_and(|kind| match kind {
        vn_core::NumKind::Int(vn_core::IntKind::U64) => {
            (ctx.is_int(*value) && ctx.as_int(*value) >= 0)
                || ctx
                    .as_bigint(*value)
                    .is_some_and(|big| u64::try_from(big).is_ok())
        }
        vn_core::NumKind::Int(width) => {
            ctx.is_int(*value) && width.contains(i128::from(ctx.as_int(*value)))
        }
        vn_core::NumKind::Float(width) => {
            value.is_f64() && {
                let x = value.as_f64();
                x.is_nan() || width.round(x) == x
            }
        }
    });
    Ok(VmValue::from_bool(fits))
}

fn u64_binary_native(ctx: &mut dyn NativeCtx, args: &[VmValue]) -> NativeFnResult {
    let [lhs, rhs, op] = args else {
        return Err(NativeError::type_error(
            "u64-binary: expected two operands and an operator",
        ));
    };
    let op = usize::try_from(ctx.as_int(*op))
        .ok()
        .and_then(|at| vn_core::BinOp::ALL.get(at).copied())
        .ok_or_else(|| NativeError::type_error("u64-binary: unknown operator"))?;
    let (a, b) = (u64_operand(ctx, *lhs)?, u64_operand(ctx, *rhs)?);
    match vn_core::u64_binary(op, a, b) {
        Ok(vn_core::U64Outcome::Test(holds)) => Ok(VmValue::from_bool(holds)),
        Ok(vn_core::U64Outcome::Value(value)) => Ok(match i64::try_from(value) {
            Ok(small) => VmValue::from_int(small),
            Err(_) => ctx.alloc_bigint(value.into()),
        }),
        Err(fault) => Err(u64_fault(fault, op, a, b)),
    }
}

fn u64_operand(ctx: &mut dyn NativeCtx, value: VmValue) -> Result<u64, NativeError> {
    let operand = if value.is_int() {
        u64::try_from(value.as_int()).ok()
    } else {
        ctx.as_bigint(value).and_then(|big| u64::try_from(big).ok())
    };
    operand.ok_or_else(|| NativeError::type_error("u64-binary: an operand is not a u64"))
}

#[cold]
fn u64_fault(fault: vn_core::U64Fault, op: vn_core::BinOp, a: u64, b: u64) -> NativeError {
    let written = format!("{a} {} {b}", op.symbol());
    match fault {
        vn_core::U64Fault::DivisionByZero => {
            NativeError::division_by_zero(format!("{written}: division by zero"))
        }
        vn_core::U64Fault::Overflow => {
            NativeError::integer_overflow(format!("integer overflow: {written} does not fit u64"))
        }
        vn_core::U64Fault::ShiftAmount => NativeError::range_error(format!(
            "{written}: the shift amount must be within 0..={}",
            vn_core::SHIFT_MAX
        )),
        vn_core::U64Fault::NotNumeric => {
            NativeError::type_error(format!("{written}: not a u64 operation"))
        }
    }
}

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
        Some(boundary) => boundary.copy(*value),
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

pub(crate) fn runtime_op(op_id: u64) -> Option<NativeFn> {
    static BY_ID: std::sync::OnceLock<[NativeFn; vn_core::runtime_ops::RuntimeOp::COUNT]> =
        std::sync::OnceLock::new();
    let by_id = BY_ID.get_or_init(|| RUNTIME_OPS.map(|(_, native)| native));
    by_id.get(usize::try_from(op_id).ok()?).copied()
}

pub fn native_op(op_id: u64) -> Option<NativeFn> {
    runtime_op(op_id).or_else(|| {
        crate::native_provider::natives()
            .find_entry(op_id)
            .map(|entry| entry.func)
    })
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
        return class
            .statics
            .borrow()
            .get(name)
            .copied()
            .unwrap_or_else(VmValue::null);
    }
    NativeCtx::get_field(ctx, recv, name).unwrap_or_else(VmValue::null)
}

const INLINE_WITNESSES: usize = 4;

struct Witnesses {
    inline: [VmValue; INLINE_WITNESSES],
    len: usize,
    spilled: Vec<VmValue>,
}

impl Witnesses {
    fn as_slice(&self) -> &[VmValue] {
        if self.spilled.is_empty() {
            &self.inline[..self.len]
        } else {
            &self.spilled
        }
    }
}

fn resolve_witnesses(
    ctx: &ExecCtx,
    closure: &VmClosure,
    witnesses: &[ContractWitness],
) -> Witnesses {
    let globals = ctx.globals_ref();
    let resolve = |witness: &ContractWitness| {
        match witness {
            ContractWitness::Slot(slot) => {
                globals.get_by_index(closure.module_base as usize + *slot as usize)
            }
            ContractWitness::Name(name) => globals.get_by_name(name),
        }
        .unwrap_or_else(VmValue::null)
    };
    let mut resolved = Witnesses {
        inline: [VmValue::null(); INLINE_WITNESSES],
        len: witnesses.len().min(INLINE_WITNESSES),
        spilled: Vec::new(),
    };
    if witnesses.len() > INLINE_WITNESSES {
        resolved.spilled = witnesses.iter().map(resolve).collect();
    } else {
        for (slot, witness) in witnesses.iter().enumerate() {
            resolved.inline[slot] = resolve(witness);
        }
    }
    resolved
}

fn check_args(
    heap: &crate::heap::Heap,
    stack_floor: u64,
    args: &[VmValue],
    given: &[VmValue],
    fixed: &[TypeDesc],
    rest: Option<&TypeDesc>,
    witnesses: &[VmValue],
) -> Result<(), NativeError> {
    for (i, arg) in args.iter().enumerate() {
        let Some(expected) = fixed.get(i).or(rest) else {
            break;
        };
        let scalar_float = matches!(expected, TypeDesc::Num(vn_core::NumKind::Float(_)))
            || matches!(expected, TypeDesc::Nullable(inner) if matches!(**inner, TypeDesc::Num(vn_core::NumKind::Float(_))));
        if !(scalar_float && arg.is_int())
            && fit(heap, stack_floor, *arg, expected, witnesses).is_none()
        {
            return Err(mismatch(format!(
                "type mismatch: argument {} expected '{expected}', got '{}'",
                i + 1,
                kind_of_val(given.get(i).copied().unwrap_or(*arg), heap)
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
        .get_or_init(|| TypeDesc::decode(&contract.desc))
    else {
        return Ok(());
    };
    let TypeDesc::Args { fixed, rest } = desc else {
        return Ok(());
    };
    let witnesses = resolve_witnesses(ctx, closure, &contract.witnesses);
    check_args(
        &ctx.heap,
        ctx.jit.stack_floor,
        args,
        args,
        fixed,
        rest.as_deref(),
        witnesses.as_slice(),
    )?;
    Ok(())
}

impl Boundary for ExecCtx {
    fn copy(&mut self, value: VmValue) -> NativeFnResult {
        crate::exec::props::copy_value(value, &mut self.heap)
            .map_err(|error| NativeError::type_error(error.to_string()))
    }

    fn meta(&mut self, target: VmValue, key: vn_core::MetaKey) -> NativeFnResult {
        crate::exec::props::meta::resolve_meta(target, key, &mut self.heap)
            .map_err(|error| NativeError::type_error(error.to_string()))
    }

    fn conform(&mut self, value: VmValue, desc: &str, witnesses: &[VmValue]) -> NativeFnResult {
        crate::exec::conform::conform(&mut self.heap, self.jit.stack_floor, value, desc, witnesses)
    }

    fn decode(&mut self, value: VmValue, desc: &str, witnesses: &[VmValue]) -> NativeFnResult {
        crate::exec::conform::decode(&mut self.heap, self.jit.stack_floor, value, desc, witnesses)
    }

    fn parse_typed(&mut self, text: VmValue, desc: &str, witnesses: &[VmValue]) -> NativeFnResult {
        crate::exec::conform::parse_typed(self, text, desc, witnesses)
    }

    fn verify_call(&mut self, callee: VmValue, args: &[VmValue]) -> Result<(), NativeError> {
        verify_call(self, callee, args)
    }

    fn method_callee(&self, recv: VmValue, name: &str) -> VmValue {
        method_callee(self, recv, name)
    }

    fn class_method(&self, class: VmValue, name: &str) -> VmValue {
        class_method(self, class, name)
    }

    fn inherited(
        &mut self,
        home: VmValue,
        receiver: VmValue,
        name: &str,
        accessor: bool,
    ) -> NativeFnResult {
        let parent = match self.heap.heap_ref(home).and_then(|at| self.heap.get(at)) {
            Some(HeapObj::Class(class)) => class.superclass.borrow().clone(),
            Some(
                HeapObj::Str(_)
                | HeapObj::Array(_)
                | HeapObj::Tuple(_)
                | HeapObj::Object(_)
                | HeapObj::Buffer(_)
                | HeapObj::Module(_)
                | HeapObj::FrozenModule(_)
                | HeapObj::VmClosure(_)
                | HeapObj::NativeFn(..)
                | HeapObj::BoundMethod(_)
                | HeapObj::Map(_)
                | HeapObj::Set(_)
                | HeapObj::Task(_)
                | HeapObj::TaskHandle(_)
                | HeapObj::Range(_)
                | HeapObj::Generator(_)
                | HeapObj::Spread(_)
                | HeapObj::BigInt(_)
                | HeapObj::Decimal(_)
                | HeapObj::EnumVariant(_),
            )
            | None => None,
        };
        let found = parent.as_ref().and_then(|class| {
            if accessor {
                class.find_accessor(vn_core::AccessorKind::Get, name)
            } else {
                class.find_method(name)
            }
        });
        match found {
            Some(member) => Ok(crate::exec::props::bind_method_to_receiver(
                &mut self.heap,
                receiver,
                member,
                parent,
            )),
            None => Err(NativeError::rethrow(
                vn_core::RuntimeErrorKind::TypeError,
                format!("super: the parent class has no member '{name}'"),
                None,
            )),
        }
    }
}
