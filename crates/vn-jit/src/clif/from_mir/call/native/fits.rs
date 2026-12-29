use cranelift_codegen::ir::{condcodes::IntCC, types, Block, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;

use super::super::super::{heap, Ctx};
use crate::clif::emit::{call_helper, cold_block};
use vn_core::runtime_ops::RuntimeOp;
use vn_core::TypeDesc;
use vn_types::cell::{
    CELL_KIND_ARRAY, CELL_KIND_INSTANCE, CELL_KIND_MAP, CELL_KIND_SET, CELL_KIND_VARIANT,
    HEADER_BYTES, HEADER_KIND_OFF, HEADER_TYPE_OFF, INST_CELL_DATA_OFF,
};
use vn_types::ssa::{SsaOp, ValueId};
use vn_types::type_answers::TypeAnswers;
use vn_types::value::VARIANT_CLASS_ID_OFF;
use vn_types::vm_value::{KIND_HEAP, KIND_MASK};
use vn_types::INST_CLASS_ID_OFF;

pub(in crate::clif::from_mir) fn is_a_sealed_type_test(op_id: u64) -> bool {
    op_id == RuntimeOp::Fits.id()
}

enum Wanted {
    Container(u8),
    Declared { kind: u8, class_off: usize },
    Several,
}

fn wanted_of(ctx: &Ctx<'_>, token: ValueId) -> Result<Wanted, String> {
    let spelled = ctx
        .mir
        .blocks
        .iter()
        .flat_map(|block| &block.insts)
        .find(|inst| inst.def() == Some(token))
        .and_then(|inst| inst.op.source());
    let Some(SsaOp::ConstType(text)) = spelled else {
        return Ok(Wanted::Several);
    };
    let desc = TypeDesc::decode(text).ok_or("from_mir: malformed type of a type test")?;
    Ok(match desc {
        TypeDesc::Array(_) => Wanted::Container(CELL_KIND_ARRAY),
        TypeDesc::Map(..) => Wanted::Container(CELL_KIND_MAP),
        TypeDesc::Set(_) => Wanted::Container(CELL_KIND_SET),
        TypeDesc::Class { .. } => Wanted::Declared {
            kind: CELL_KIND_INSTANCE,
            class_off: INST_CELL_DATA_OFF + INST_CLASS_ID_OFF,
        },
        TypeDesc::Any
        | TypeDesc::Null
        | TypeDesc::Num(_)
        | TypeDesc::Unique { .. }
        | TypeDesc::Literal(_)
        | TypeDesc::Bool
        | TypeDesc::Str
        | TypeDesc::Char
        | TypeDesc::Bytes
        | TypeDesc::Decimal
        | TypeDesc::BigInt
        | TypeDesc::Kind(_)
        | TypeDesc::Callable { .. }
        | TypeDesc::Handle { .. }
        | TypeDesc::Tuple(_)
        | TypeDesc::Enum { .. }
        | TypeDesc::Nullable(_)
        | TypeDesc::Union(_)
        | TypeDesc::Args { .. }
        | TypeDesc::Object(_)
        | TypeDesc::Interface { .. }
        | TypeDesc::Enclosing { .. }
        | TypeDesc::Param { .. }
        | TypeDesc::Instance(_) => Wanted::Several,
    })
}

pub(in crate::clif::from_mir) fn emit_fits(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    object: ValueId,
    token: ValueId,
) -> Result<Value, String> {
    let wanted = wanted_of(ctx, token)?;
    let (tag, cell) = heap::boxed_parts(b, ctx, values, object)?;
    let (token_tag, token) = heap::boxed_parts(b, ctx, values, token)?;
    let wanted_id = b.ins().ireduce(types::I32, token);
    let flags = MemFlagsData::trusted();
    let ask = cold_block(b);
    let done = b.create_block();
    let answer = b.append_block_param(done, types::I64);
    let on_heap = b.create_block();
    let refused = b.create_block();
    let elsewhere = match wanted {
        Wanted::Container(_) | Wanted::Declared { .. } => refused,
        Wanted::Several => ask,
    };
    let low = b.ins().band_imm_u(tag, KIND_MASK as i64);
    let is_heap = b.ins().icmp_imm_u(IntCC::Equal, low, KIND_HEAP as i64);
    b.ins().brif(is_heap, on_heap, &[], elsewhere, &[]);

    b.switch_to_block(on_heap);
    let kind = b
        .ins()
        .uload8(types::I64, flags, cell, HEADER_KIND_OFF as i32);
    match wanted {
        Wanted::Container(shape) => {
            shaped_as(b, kind, shape, refused);
            let sealed = b
                .ins()
                .load(types::I32, flags, cell, HEADER_TYPE_OFF as i32);
            let same = b.ins().icmp(IntCC::Equal, sealed, wanted_id);
            let same = b.ins().uextend(types::I64, same);
            let past = b.ins().iadd_imm_u(sealed, 1);
            let unproven = b.ins().icmp_imm_u(IntCC::UnsignedLessThanOrEqual, past, 1);
            b.ins().brif(unproven, ask, &[], done, &[same.into()]);
        }
        Wanted::Declared {
            kind: shape,
            class_off,
        } => {
            shaped_as(b, kind, shape, refused);
            let class = b.ins().uload32(flags, cell, class_off as i32);
            recall(b, ctx, (cell, class), wanted_id, done, ask);
        }
        Wanted::Several => {
            let class = class_of(b, cell, kind);
            recall(b, ctx, (cell, class), wanted_id, done, ask);
        }
    }

    b.switch_to_block(refused);
    let no = b.ins().iconst(types::I64, 0);
    b.ins().jump(done, &[no.into()]);

    b.switch_to_block(ask);
    let asked = call_helper(
        b,
        ctx.cc,
        ctx.helpers.type_fits,
        &[ctx.exec_ctx, tag, cell, token_tag, token],
    );
    b.ins().jump(done, &[asked.into()]);

    b.switch_to_block(done);
    Ok(answer)
}

fn shaped_as(b: &mut FunctionBuilder, kind: Value, shape: u8, refused: Block) {
    let matching = b.create_block();
    let same = b.ins().icmp_imm_u(IntCC::Equal, kind, i64::from(shape));
    b.ins().brif(same, matching, &[], refused, &[]);
    b.switch_to_block(matching);
}

fn recall(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    (cell, class): (Value, Value),
    wanted: Value,
    done: Block,
    ask: Block,
) {
    let flags = MemFlagsData::trusted();
    let wanted = b.ins().uextend(types::I64, wanted);
    let sealed = b.ins().uload32(flags, cell, HEADER_TYPE_OFF as i32);
    let mixed = b.ins().bxor(sealed, class);
    let mixed = b.ins().bxor(mixed, wanted);
    let slot = b.ins().band_imm_u(mixed, TypeAnswers::SLOT_MASK as i64);
    let slot = b.ins().ishl_imm_u(slot, i64::from(TypeAnswers::SLOT_SCALE));
    let heap_at = b.ins().load(
        types::I64,
        flags,
        ctx.exec_ctx,
        ctx.helpers.heap_field_offset as i32,
    );
    let slot = b.ins().iadd(heap_at, slot);
    let base = ctx.helpers.instance_alloc.type_answers_off;
    let held_off = (base + TypeAnswers::HELD_OFF) as i32;
    let held = b.ins().load(types::I64, flags, slot, held_off);
    let class = b
        .ins()
        .ishl_imm_u(class, i64::from(TypeAnswers::CLASS_SHIFT));
    let identity = b.ins().bor(class, sealed);
    let known = b.ins().icmp(IntCC::Equal, held, identity);
    let read = b.create_block();
    b.ins().brif(known, read, &[], ask, &[]);

    b.switch_to_block(read);
    let told_off = (base + TypeAnswers::TOLD_OFF) as i32;
    let told = b.ins().load(types::I64, flags, slot, told_off);
    let question = b
        .ins()
        .ishl_imm_u(wanted, i64::from(TypeAnswers::WANTED_SHIFT));
    let told = b.ins().bxor(told, question);
    let answered = b.ins().icmp_imm_u(IntCC::UnsignedLessThanOrEqual, told, 1);
    b.ins().brif(answered, done, &[told.into()], ask, &[]);
}

fn class_of(b: &mut FunctionBuilder, cell: Value, kind: Value) -> Value {
    let flags = MemFlagsData::trusted();
    let done = b.create_block();
    let class = b.append_block_param(done, types::I64);
    for (shape, offset) in [
        (CELL_KIND_INSTANCE, INST_CELL_DATA_OFF + INST_CLASS_ID_OFF),
        (CELL_KIND_VARIANT, HEADER_BYTES + VARIANT_CLASS_ID_OFF),
    ] {
        let matching = b.create_block();
        let other = b.create_block();
        let same = b.ins().icmp_imm_u(IntCC::Equal, kind, i64::from(shape));
        b.ins().brif(same, matching, &[], other, &[]);
        b.switch_to_block(matching);
        let id = b.ins().uload32(flags, cell, offset as i32);
        b.ins().jump(done, &[id.into()]);
        b.switch_to_block(other);
    }
    let none = b.ins().iconst(types::I64, 0);
    b.ins().jump(done, &[none.into()]);
    b.switch_to_block(done);
    class
}
