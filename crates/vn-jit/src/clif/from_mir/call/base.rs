use cranelift_codegen::ir::{InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::{load_value, Ctx, Out};
use super::invoke::{boxed_window, emit_invoke};
use super::native_entry::{self, NativeCall};
use vn_types::ssa::ValueId;

pub(crate) fn emit_call(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    callee: ValueId,
    args: &[ValueId],
    dest: Option<ValueId>,
) -> Result<Out, String> {
    if !super::super::store::is_heap(ctx.mir.value_ty(callee)) {
        return Err("from_mir: call through a scalar callee".into());
    }
    let callee_v = load_value(b, ctx, values, callee)?;
    closure_call(b, ctx, values, callee_v, args, dest)
}

pub(crate) fn closure_call(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    callee_v: Value,
    args: &[ValueId],
    dest: Option<ValueId>,
) -> Result<Out, String> {
    let call = NativeCall {
        callee: callee_v,
        receiver: callee_v,
        args,
        dest,
    };
    native_entry::emit(b, ctx, values, call, |b| {
        let window = boxed_window(b, ctx, values, callee_v, args)?;
        let (ctag, cpayload) = b.ins().isplit(callee_v);
        emit_invoke(b, ctx, window, (ctag, cpayload), args.len() + 1)
    })
}
