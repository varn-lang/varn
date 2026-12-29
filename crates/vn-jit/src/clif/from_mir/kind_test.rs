use cranelift_codegen::ir::{condcodes::IntCC, types, InstBuilder, MemFlagsData, Value};
use cranelift_frontend::FunctionBuilder;
use vn_core::{KindQuery, RuntimeKind, ValueForm};
use vn_types::cell::{CELL_KIND_TEXT, HEADER_KIND_OFF, HEADER_TYPE_OFF};
use vn_types::ssa::ValueId;
use vn_types::vm_value::{
    FormWord, KIND_BOOL, KIND_CHAR, KIND_ENUM, KIND_FLOAT, KIND_HEAP, KIND_INT, KIND_NULL, KIND_SSO,
};

use super::super::emit::{call_helper, cold_block};
use super::{heap, Ctx};

enum Held {
    Scalar(u64),
    Text,
    Variant,
    Cell(Option<ValueForm>),
    Stamped,
}

fn held(kind: RuntimeKind) -> Held {
    match kind {
        RuntimeKind::Null => Held::Scalar(KIND_NULL),
        RuntimeKind::Bool => Held::Scalar(KIND_BOOL),
        RuntimeKind::Int => Held::Scalar(KIND_INT),
        RuntimeKind::Float => Held::Scalar(KIND_FLOAT),
        RuntimeKind::Char => Held::Scalar(KIND_CHAR),
        RuntimeKind::Str => Held::Text,
        RuntimeKind::Enum | RuntimeKind::Variant => Held::Variant,
        RuntimeKind::BigInt => Held::Cell(Some(ValueForm::BigInt)),
        RuntimeKind::Decimal => Held::Cell(Some(ValueForm::Decimal)),
        RuntimeKind::Array => Held::Cell(Some(ValueForm::Array)),
        RuntimeKind::Map => Held::Cell(Some(ValueForm::Map)),
        RuntimeKind::Set => Held::Cell(Some(ValueForm::Set)),
        RuntimeKind::Bytes => Held::Cell(Some(ValueForm::Bytes)),
        RuntimeKind::Tuple
        | RuntimeKind::Object
        | RuntimeKind::Class
        | RuntimeKind::Function
        | RuntimeKind::GeneratorCursor
        | RuntimeKind::Task
        | RuntimeKind::Range
        | RuntimeKind::Opaque
        | RuntimeKind::TaskHandle
        | RuntimeKind::AsyncGeneratorCursor => Held::Cell(None),
        RuntimeKind::U64
        | RuntimeKind::F32
        | RuntimeKind::I8
        | RuntimeKind::I16
        | RuntimeKind::I32
        | RuntimeKind::U8
        | RuntimeKind::U16
        | RuntimeKind::U32
        | RuntimeKind::Unique => Held::Stamped,
    }
}

fn is_text(b: &mut FunctionBuilder, ctx: &Ctx<'_>, low: Value, payload: Value) -> Value {
    let flags = MemFlagsData::trusted();
    let done = b.create_block();
    b.append_block_param(done, types::I8);
    let other = b.create_block();
    let cell = b.create_block();
    let written = b.create_block();
    let short = b.ins().icmp_imm_u(IntCC::Equal, low, KIND_SSO as i64);
    b.ins().brif(short, done, &[short.into()], other, &[]);

    b.switch_to_block(other);
    let on_heap = b.ins().icmp_imm_u(IntCC::Equal, low, KIND_HEAP as i64);
    b.ins().brif(on_heap, cell, &[], done, &[on_heap.into()]);

    b.switch_to_block(cell);
    let kind = b
        .ins()
        .uload8(types::I64, flags, payload, HEADER_KIND_OFF as i32);
    let is_str = b
        .ins()
        .icmp_imm_u(IntCC::Equal, kind, ctx.helpers.array_layout.str_tag as i64);
    b.ins().brif(is_str, written, &[], done, &[is_str.into()]);

    b.switch_to_block(written);
    let held = b
        .ins()
        .load(types::I32, flags, payload, HEADER_TYPE_OFF as i32);
    let shifted = b.ins().iadd_imm_u(held, 1);
    let unmarked = b
        .ins()
        .icmp_imm_u(IntCC::UnsignedLessThanOrEqual, shifted, 1);
    b.ins().jump(done, &[unmarked.into()]);

    b.switch_to_block(done);
    b.block_params(done)[0]
}

fn is_cell_of(b: &mut FunctionBuilder, low: Value, payload: Value, kind: u8) -> Value {
    let done = b.create_block();
    b.append_block_param(done, types::I8);
    let cell = b.create_block();
    let on_heap = b.ins().icmp_imm_u(IntCC::Equal, low, KIND_HEAP as i64);
    b.ins().brif(on_heap, cell, &[], done, &[on_heap.into()]);

    b.switch_to_block(cell);
    let held = b.ins().uload8(
        types::I64,
        MemFlagsData::trusted(),
        payload,
        HEADER_KIND_OFF as i32,
    );
    let same = b.ins().icmp_imm_u(IntCC::Equal, held, i64::from(kind));
    b.ins().jump(done, &[same.into()]);

    b.switch_to_block(done);
    b.block_params(done)[0]
}

fn has_form(b: &mut FunctionBuilder, low: Value, payload: Value, form: ValueForm) -> Value {
    match FormWord::of(form) {
        FormWord::Tag(kind) => b.ins().icmp_imm_u(IntCC::Equal, low, kind as i64),
        FormWord::Cell(kind) => is_cell_of(b, low, payload, kind),
        FormWord::Text => {
            let done = b.create_block();
            b.append_block_param(done, types::I8);
            let other = b.create_block();
            let short = b.ins().icmp_imm_u(IntCC::Equal, low, KIND_SSO as i64);
            b.ins().brif(short, done, &[short.into()], other, &[]);
            b.switch_to_block(other);
            let written = is_cell_of(b, low, payload, CELL_KIND_TEXT);
            b.ins().jump(done, &[written.into()]);
            b.switch_to_block(done);
            b.block_params(done)[0]
        }
    }
}

fn ask(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    (tag, payload): (Value, Value),
    kind: RuntimeKind,
) -> Value {
    let wanted = b
        .ins()
        .iconst(types::I64, i64::from(KindQuery::Exactly(kind).bits()));
    let answer = call_helper(
        b,
        ctx.cc,
        ctx.helpers.kind_test,
        &[ctx.exec_ctx, tag, payload, wanted],
    );
    b.ins().ireduce(types::I8, answer)
}

pub(super) fn emit(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    operand: ValueId,
    query: KindQuery,
) -> Result<Value, String> {
    let parts = heap::boxed_parts(b, ctx, values, operand)?;
    let holds = answered(b, ctx, parts, query);
    Ok(b.ins().uextend(types::I64, holds))
}

fn answered(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    parts: (Value, Value),
    query: KindQuery,
) -> Value {
    let (tag, payload) = parts;
    const _: () = assert!(vn_types::vm_value::KIND_MASK == u8::MAX as u64);
    let low = b.ins().ireduce(types::I8, tag);
    let kind = match query {
        KindQuery::Form(form) => return has_form(b, low, payload, form),
        KindQuery::Exactly(kind) => kind,
    };
    match held(kind) {
        Held::Scalar(want) => b.ins().icmp_imm_u(IntCC::Equal, tag, want as i64),
        Held::Text => is_text(b, ctx, low, payload),
        Held::Stamped => ask(b, ctx, parts, kind),
        Held::Variant => {
            let done = b.create_block();
            b.append_block_param(done, types::I8);
            let other = b.create_block();
            let marked = cold_block(b);
            let cell = b.create_block();
            let plain = b.ins().icmp_imm_u(IntCC::Equal, tag, KIND_ENUM as i64);
            b.ins().brif(plain, done, &[plain.into()], other, &[]);

            b.switch_to_block(other);
            let scalar = b.ins().icmp_imm_u(IntCC::Equal, low, KIND_ENUM as i64);
            b.ins().brif(scalar, marked, &[], cell, &[]);

            b.switch_to_block(marked);
            let answer = ask(b, ctx, parts, kind);
            b.ins().jump(done, &[answer.into()]);

            b.switch_to_block(cell);
            let answer = is_cell_of_kind(b, ctx, parts, low, Some(ValueForm::EnumCell), kind);
            b.ins().jump(done, &[answer.into()]);

            b.switch_to_block(done);
            b.block_params(done)[0]
        }
        Held::Cell(form) => is_cell_of_kind(b, ctx, parts, low, form, kind),
    }
}

fn is_cell_of_kind(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    parts: (Value, Value),
    low: Value,
    form: Option<ValueForm>,
    kind: RuntimeKind,
) -> Value {
    let done = b.create_block();
    b.append_block_param(done, types::I8);
    let shaped = b.create_block();
    let marked = cold_block(b);
    let same = match form {
        Some(form) => has_form(b, low, parts.1, form),
        None => b.ins().icmp_imm_u(IntCC::Equal, low, KIND_HEAP as i64),
    };
    b.ins().brif(same, shaped, &[], done, &[same.into()]);

    b.switch_to_block(shaped);
    if form.is_some() {
        let mark = b.ins().load(
            types::I32,
            MemFlagsData::trusted(),
            parts.1,
            HEADER_TYPE_OFF as i32,
        );
        b.ins().brif(mark, marked, &[], done, &[same.into()]);
    } else {
        b.ins().jump(marked, &[]);
    }

    b.switch_to_block(marked);
    let answer = ask(b, ctx, parts, kind);
    b.ins().jump(done, &[answer.into()]);

    b.switch_to_block(done);
    b.block_params(done)[0]
}
