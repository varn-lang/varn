use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::emit::{box_bool, box_found_index, box_int};
use super::super::{heap, Ctx};
use super::invoke::boxed_window;
use vn_types::ssa::ValueId;
mod helpers;
use helpers::*;

pub(crate) fn emit_call_native_op(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    object: ValueId,
    args: &[ValueId],
    op_id: u64,
) -> Result<Value, String> {
    let frame = ctx.frame_for("native call")?;
    if args.is_empty() && op_id == vn_core::op_id::KnownOp::IntToString.id() {
        return heap::emit_unary_boxed(b, ctx, values, object, ctx.helpers.to_string);
    }
    let receiver = heap::boxed_value(b, ctx, values, object)?;
    if args.len() == 1 && op_id == vn_core::runtime_ops::RuntimeOp::Stamp.id() {
        let (_, token_payload) = heap::boxed_parts(b, ctx, values, args[0])?;
        return Ok(emit_stamp(b, receiver, token_payload));
    }
    if args.len() <= 1 && op_id == vn_core::op_id::KnownOp::GeneratorNext.id() {
        return emit_generator_next(b, ctx, receiver);
    }
    if args.len() == 1 && op_id == vn_core::op_id::KnownOp::StrCharCodeAt.id() {
        let (recv_tag, recv_payload) = b.ins().isplit(receiver);
        let (pos_tag, pos_payload) = heap::boxed_parts(b, ctx, values, args[0])?;
        return emit_char_code_at(b, ctx, recv_tag, recv_payload, pos_tag, pos_payload);
    }
    if args.len() == 1 && op_id == vn_core::runtime_ops::RuntimeOp::StrIndex.id() {
        let (recv_tag, recv_payload) = b.ins().isplit(receiver);
        let (pos_tag, pos_payload) = heap::boxed_parts(b, ctx, values, args[0])?;
        crate::clif::from_mir::exceptions::call_checked(
            b,
            ctx,
            ctx.helpers.str_char_at,
            &[frame.exec_ctx, recv_tag, recv_payload, pos_tag, pos_payload],
        )?;
        return Ok(crate::clif::emit::load_native_result(
            b,
            ctx.helpers,
            frame.exec_ctx,
        ));
    }
    if args.len() == 1 {
        let (recv_tag, recv_payload) = b.ins().isplit(receiver);
        let (arg_tag, arg_payload) = heap::boxed_parts(b, ctx, values, args[0])?;
        if op_id == vn_core::op_id::KnownOp::StrStartsWith.id() {
            let r = crate::clif::from_mir::exceptions::call_checked_value(
                b,
                ctx,
                ctx.helpers.str_starts_with,
                &[frame.exec_ctx, recv_tag, recv_payload, arg_tag, arg_payload],
            )?;
            return Ok(box_bool(b, r));
        }
        if op_id == vn_core::op_id::KnownOp::StrEndsWith.id() {
            let r = crate::clif::from_mir::exceptions::call_checked_value(
                b,
                ctx,
                ctx.helpers.str_ends_with,
                &[frame.exec_ctx, recv_tag, recv_payload, arg_tag, arg_payload],
            )?;
            return Ok(box_bool(b, r));
        }
        if op_id == vn_core::op_id::KnownOp::StrIndexOf.id() {
            let r = crate::clif::from_mir::exceptions::call_checked_value(
                b,
                ctx,
                ctx.helpers.str_index_of,
                &[frame.exec_ctx, recv_tag, recv_payload, arg_tag, arg_payload],
            )?;
            return Ok(box_found_index(b, r));
        }
        if op_id == vn_core::op_id::KnownOp::StrIncludes.id() {
            let r = crate::clif::from_mir::exceptions::call_checked_value(
                b,
                ctx,
                ctx.helpers.str_includes,
                &[frame.exec_ctx, recv_tag, recv_payload, arg_tag, arg_payload],
            )?;
            return Ok(box_bool(b, r));
        }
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
    if op_id == vn_core::op_id::KnownOp::StrSubstring.id() && (args.len() == 1 || args.len() == 2) {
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
            ctx.helpers.str_substring,
            &[
                frame.exec_ctx,
                recv_tag,
                recv_payload,
                start_tag,
                start_payload,
                has_end_v,
                end_tag,
                end_payload,
            ],
        )?;
        return Ok(crate::clif::emit::load_native_result(
            b,
            ctx.helpers,
            frame.exec_ctx,
        ));
    }
    if op_id == vn_core::op_id::KnownOp::StrSlice.id() && (args.len() == 1 || args.len() == 2) {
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
            ctx.helpers.str_slice_range,
            &[
                frame.exec_ctx,
                recv_tag,
                recv_payload,
                start_tag,
                start_payload,
                has_end_v,
                end_tag,
                end_payload,
            ],
        )?;
        return Ok(crate::clif::emit::load_native_result(
            b,
            ctx.helpers,
            frame.exec_ctx,
        ));
    }
    let window = boxed_window(b, ctx, values, receiver, args)?;
    let slot = {
        let mut natives = ctx.natives.borrow_mut();
        natives.push(op_id);
        natives.len() - 1
    };
    let fn_v = crate::clif::reloc::abs_value(b, vn_jit_image::AbsSym::Native(slot as u32));
    let op_v = b.ins().iconst(types::I64, op_id as i64);
    let total = b.ins().iconst(types::I64, (args.len() + 1) as i64);
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.jit_call_native_window,
        &[frame.exec_ctx, fn_v, op_v, window, total],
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
