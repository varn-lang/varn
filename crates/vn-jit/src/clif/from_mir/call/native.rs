use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::{arrays, heap, text, Ctx};
use super::invoke::boxed_window;
use super::method::probe::str_probe;
use vn_core::intrinsic_ops::StrProbe;
use vn_types::ssa::ValueId;
mod helpers;
mod reads;
mod table_probe;
mod writes;
use helpers::*;
pub(in crate::clif::from_mir) use reads::emit_map_get;
pub(in crate::clif::from_mir) use writes::emit_map_set;

pub(crate) fn emit_call_native_op(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    object: ValueId,
    args: &[ValueId],
    op_id: u64,
) -> Result<Value, String> {
    if let Some(read) = reads::emit_read(b, ctx, values, object, args, op_id)? {
        return Ok(read);
    }
    let frame = ctx.frame_for("native call")?;
    if let Some(written) = writes::emit_write(b, ctx, values, object, args, op_id)? {
        return Ok(written);
    }
    if args.is_empty() && op_id == vn_core::op_id::KnownOp::IntToString.id() {
        return heap::emit_unary_boxed(b, ctx, values, object, ctx.helpers.to_string);
    }
    let receiver = heap::boxed_value(b, ctx, values, object)?;
    if args.len() == 1 && op_id == vn_core::runtime_ops::RuntimeOp::Stamp.id() {
        let (token_tag, token_payload) = heap::boxed_parts(b, ctx, values, args[0])?;
        return emit_stamp(b, ctx, receiver, (token_tag, token_payload));
    }
    if args.len() <= 1 && op_id == vn_core::op_id::KnownOp::GeneratorResume.id() {
        return emit_generator_resume(b, ctx, receiver);
    }
    if args.len() == 1 && op_id == vn_core::op_id::KnownOp::StrCharCodeAt.id() {
        let receiver = b.ins().isplit(receiver);
        let at = heap::boxed_parts(b, ctx, values, args[0])?;
        return text::emit_char_code_at(b, ctx, receiver, at);
    }
    if args.len() == 1 && op_id == vn_core::runtime_ops::RuntimeOp::StrIndex.id() {
        let receiver = b.ins().isplit(receiver);
        let at = heap::boxed_parts(b, ctx, values, args[0])?;
        return text::emit_char_at(b, ctx, receiver, at);
    }
    if args.len() == 1 && op_id == vn_core::runtime_ops::RuntimeOp::StrStep.id() {
        let receiver = b.ins().isplit(receiver);
        let offset = heap::boxed_parts(b, ctx, values, args[0])?;
        return text::emit_step(b, ctx, receiver, offset);
    }
    if args.is_empty() && op_id == vn_core::runtime_ops::RuntimeOp::CharOf.id() {
        let (_, code) = b.ins().isplit(receiver);
        let kind = b
            .ins()
            .iconst(types::I64, vn_types::vm_value::KIND_CHAR as i64);
        return Ok(b.ins().iconcat(kind, code));
    }
    if let Some(probe) = probe_of(op_id).filter(|_| args.len() == 1) {
        let receiver = b.ins().isplit(receiver);
        let argument = heap::boxed_parts(b, ctx, values, args[0])?;
        return str_probe(b, ctx, probe, receiver, argument);
    }
    if op_id == vn_core::op_id::KnownOp::StrSplit.id()
        && args.len() <= 1
        && args
            .iter()
            .all(|&separator| ctx.mir.value_ty(separator) == vn_types::register_meta::SlotKind::Str)
    {
        let (recv_tag, recv_payload) = b.ins().isplit(receiver);
        let argc_v = b.ins().iconst(types::I64, args.len() as i64);
        let (sep_tag, sep_payload) = if args.len() == 1 {
            heap::boxed_parts(b, ctx, values, args[0])?
        } else {
            (b.ins().iconst(types::I64, 0), b.ins().iconst(types::I64, 0))
        };
        crate::clif::from_mir::exceptions::call_checked(
            b,
            ctx,
            ctx.helpers.str_split,
            &[
                frame.exec_ctx,
                recv_tag,
                recv_payload,
                argc_v,
                sep_tag,
                sep_payload,
            ],
        )?;
        return Ok(crate::clif::emit::load_native_result(
            b,
            ctx.helpers,
            frame.exec_ctx,
        ));
    }
    let ranged = if op_id == vn_core::op_id::KnownOp::StrSubstring.id() {
        Some(ctx.helpers.str_substring)
    } else if op_id == vn_core::op_id::KnownOp::StrSlice.id() {
        Some(ctx.helpers.str_slice_range)
    } else {
        None
    };
    if let Some(helper) = ranged.filter(|_| args.len() == 1 || args.len() == 2) {
        return emit_str_range(b, ctx, values, helper, receiver, args);
    }
    if args.is_empty()
        && op_id == vn_core::op_id::KnownOp::ArrayPop.id()
        && let Some(storage) = arrays::poppable(ctx, object)
    {
        return arrays::emit_pop(b, ctx, receiver, storage, |b| {
            emit_window(b, ctx, values, receiver, args, op_id)
        });
    }
    emit_window(b, ctx, values, receiver, args, op_id)
}

fn emit_window(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    receiver: Value,
    args: &[ValueId],
    op_id: u64,
) -> Result<Value, String> {
    let frame = ctx.frame_for("native call")?;
    let window = boxed_window(b, ctx, values, receiver, args)?;
    let slot = {
        let mut natives = ctx.natives.borrow_mut();
        natives.push(op_id);
        natives.len() - 1
    };
    let callee = crate::clif::reloc::abs_value(b, vn_jit_image::AbsSym::Native(slot as u32));
    let total = b.ins().iconst(types::I64, (args.len() + 1) as i64);
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.jit_call_native_window,
        &[frame.exec_ctx, callee, window, total],
    )?;
    Ok(crate::clif::emit::load_native_result(
        b,
        ctx.helpers,
        frame.exec_ctx,
    ))
}

const STAMPABLE_KINDS: u64 = (1 << vn_types::vm_value::KIND_BOOL)
    | (1 << vn_types::vm_value::KIND_INT)
    | (1 << vn_types::vm_value::KIND_FLOAT)
    | (1 << vn_types::vm_value::KIND_CHAR)
    | (1 << vn_types::vm_value::KIND_U64)
    | (1 << vn_types::vm_value::KIND_F32)
    | (1 << vn_types::vm_value::KIND_ENUM);

fn probe_of(op_id: u64) -> Option<StrProbe> {
    use vn_core::op_id::KnownOp;
    [
        (KnownOp::StrStartsWith, StrProbe::StartsWith),
        (KnownOp::StrEndsWith, StrProbe::EndsWith),
        (KnownOp::StrIndexOf, StrProbe::IndexOf),
        (KnownOp::StrIncludes, StrProbe::Includes),
    ]
    .into_iter()
    .find_map(|(known, probe)| (known.id() == op_id).then_some(probe))
}

fn emit_str_range(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    helper: usize,
    receiver: Value,
    args: &[ValueId],
) -> Result<Value, String> {
    let ectx = ctx.frame_for("string range")?.exec_ctx;
    let (recv_tag, recv_payload) = b.ins().isplit(receiver);
    let (start_tag, start_payload) = heap::boxed_parts(b, ctx, values, args[0])?;
    let has_end_v = b.ins().iconst(types::I64, (args.len() - 1) as i64);
    let (end_tag, end_payload) = if args.len() == 2 {
        heap::boxed_parts(b, ctx, values, args[1])?
    } else {
        (b.ins().iconst(types::I64, 0), b.ins().iconst(types::I64, 0))
    };
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        helper,
        &[
            ectx,
            recv_tag,
            recv_payload,
            start_tag,
            start_payload,
            has_end_v,
            end_tag,
            end_payload,
        ],
    )?;
    Ok(crate::clif::emit::load_native_result(b, ctx.helpers, ectx))
}
