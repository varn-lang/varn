use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{condcodes::IntCC, types, Block, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::super::emit::call_helper;
use super::super::super::{heap, store, Ctx, Out};
use super::super::direct::{entry_out_slot, run_entered_or};
use super::super::invoke::boxed_window;
use super::super::native_entry::{self, NativeCall};
use super::super::slow_note::{code, enter_noted, note, noted_block};
use super::cache::{instance_class, probe_ways, vtable_method, Site};
use vn_jit_image::SlowCall;
use vn_types::mir::{MirTy, RefShape};
use vn_types::register_meta::SlotKind;
use vn_types::ssa::ValueId;
use vn_types::value::{ClassDirectory, ClassEntry};

#[derive(Clone, Copy)]
pub(crate) enum InvokeTarget {
    Slot(u16),
    Selector(u32),
}

fn slot_method(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    cell: Value,
    slot: u16,
    out_of_range: Block,
) -> Value {
    let flags = MemFlagsData::trusted();
    let id_off = vn_types::cell::INST_CELL_DATA_OFF + vn_types::INST_CLASS_ID_OFF;
    let id = b.ins().uload32(flags, cell, id_off as i32);
    let classes = b.ins().load(
        types::I64,
        flags,
        ctx.exec_ctx,
        ctx.helpers.call_layout.classes_off as i32,
    );
    let entries = b
        .ins()
        .load(types::I64, flags, classes, ClassDirectory::BASE_OFF as i32);
    let offset = b.ins().imul_imm_u(id, ClassEntry::SIZE as i64);
    let entry = b.ins().iadd(entries, offset);
    let count = b.ins().load(
        types::I64,
        flags,
        entry,
        ClassEntry::METHOD_COUNT_OFF as i32,
    );
    let held = b
        .ins()
        .icmp_imm_u(IntCC::UnsignedGreaterThan, count, i64::from(slot));
    let found = b.create_block();
    b.ins().brif(held, found, &[], out_of_range, &[]);
    b.switch_to_block(found);
    let methods = b
        .ins()
        .load(types::I64, flags, entry, ClassEntry::METHODS_OFF as i32);
    b.ins()
        .load(types::I128, flags, methods, i32::from(slot) * 16)
}

pub(crate) fn emit_invoke_slot(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    recv: ValueId,
    target: InvokeTarget,
    args: &[ValueId],
    cs: u16,
    dest: Option<ValueId>,
) -> Result<Out, String> {
    let frame = ctx.frame_for("invoke slot")?;
    let receiver = heap::boxed_value(b, ctx, values, recv)?;
    let kind = dest.map_or(SlotKind::Dynamic, |dest| ctx.mir.value_ty(dest));
    let landing = b.create_block();
    let landed = b.append_block_param(
        landing,
        store::clif_ty(kind).ok_or("from_mir: unsupported call destination")?,
    );
    let slow = noted_block(b);
    let (rt, rp) = b.ins().isplit(receiver);
    let slow_path = |b: &mut FunctionBuilder| -> Result<Value, String> {
        let window = boxed_window(b, ctx, values, receiver, args)?;
        let (helper, key) = match target {
            InvokeTarget::Slot(slot) => (ctx.helpers.jit_invoke_slot_window, i64::from(slot)),
            InvokeTarget::Selector(selector) => {
                (ctx.helpers.jit_interface_invoke_window, i64::from(selector))
            }
        };
        let key = b.ins().iconst(types::I64, key);
        let site = b.ins().iconst(types::I64, i64::from(cs));
        let total = b.ins().iconst(types::I64, (args.len() + 1) as i64);
        let out = entry_out_slot(b);
        let given = [frame.exec_ctx, rt, rp, key, site, window, total, out];
        let entry = call_helper(b, ctx.cc, helper, &given);
        store::drop_home_addrs(ctx);
        run_entered_or(b, ctx, entry, out)
    };

    let out_of_range = cold_block(b);
    let method = match target {
        InvokeTarget::Slot(slot) => {
            let known = matches!(
                ctx.mir.values[recv.0 as usize].ty,
                MirTy::Ref {
                    shape: RefShape::Instance,
                    nullable: false,
                }
            );
            if !known {
                instance_class(b, ctx, (rt, rp), cs, slow);
            }
            slot_method(b, ctx, rp, slot, out_of_range)
        }
        InvokeTarget::Selector(_) => {
            let class_id = instance_class(b, ctx, (rt, rp), cs, slow);
            let site = Site {
                closure: frame.closure,
                cs,
                class_id,
                arity: 2,
                slow,
                ctx,
            };
            let found = probe_ways(
                b,
                &site,
                |b, kind| {
                    b.ins().icmp_imm_u(
                        IntCC::Equal,
                        kind,
                        vn_types::chunk::ICKind::SLOT_METHOD as i64,
                    )
                },
                |b, way| {
                    let slot = b
                        .ins()
                        .uload16(types::I64, MemFlagsData::trusted(), way.entry, 4);
                    vec![way.class, slot]
                },
            );
            let count = b.ins().load(
                types::I64,
                MemFlagsData::trusted(),
                found[0],
                ctx.helpers.call_layout.class_vtable_len_off as i32,
            );
            let held = b.ins().icmp(IntCC::UnsignedLessThan, found[1], count);
            let direct = b.create_block();
            b.ins().brif(held, direct, &[], out_of_range, &[]);
            b.switch_to_block(direct);
            vtable_method(b, ctx, found[0], found[1])
        }
    };
    let call = NativeCall {
        callee: method,
        receiver,
        args,
        dest,
    };
    let direct = match native_entry::emit(b, ctx, values, call, slow_path)? {
        Out::Native(value) => value,
        Out::Boxed(value) | Out::Trusted(value) => heap::unbox_checked(b, ctx, kind, value)?,
    };
    b.ins().jump(landing, &[direct.into()]);

    b.switch_to_block(out_of_range);
    let reason = code(b, SlowCall::SlotOutOfRange);
    note(b, ctx, reason)?;
    let boxed = slow_path(b)?;
    let value = heap::unbox_checked(b, ctx, kind, boxed)?;
    b.ins().jump(landing, &[value.into()]);

    enter_noted(b, ctx, slow)?;
    let boxed = slow_path(b)?;
    let value = heap::unbox_checked(b, ctx, kind, boxed)?;
    b.ins().jump(landing, &[value.into()]);

    b.switch_to_block(landing);
    Ok(Out::Native(landed))
}
