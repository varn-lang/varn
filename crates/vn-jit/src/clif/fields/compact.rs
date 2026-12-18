use crate::clif::emit::cold_block;
use cranelift_codegen::ir::{condcodes::IntCC, types, Block, InstBuilder, Value};
use cranelift_codegen::isa::CallConv;
use cranelift_frontend::{FunctionBuilder, Variable};
use vn_core::layout::{
    ScalarRepr, TypeLayout, COMPACT_BOOL_NULL, COMPACT_CHAR_NULL, COMPACT_F32_NULL,
    COMPACT_NARROW_NULL, COMPACT_REF_NULL, COMPACT_VARIANT_NULL,
};
use vn_types::register_meta::SlotKind;
use vn_types::vm_value::{
    KIND_BOOL, KIND_CHAR, KIND_ENUM, KIND_F32, KIND_HEAP, KIND_INT, KIND_NULL,
};

use super::super::emit::{self, call_helper_void, unbox_f64_coerce};
use vn_jit_image::JitHelpers;
mod store;
pub(crate) use store::*;

pub(crate) struct FieldIo<'a> {
    pub helpers: &'a JitHelpers,
    pub cc: CallConv,
    pub exec_ctx: Value,
    pub landing: Option<Block>,
    pub err_ret: Option<Block>,
    pub site: Option<emit::SiteStore>,

    pub trusted_instance: bool,
}

pub(crate) fn cached_base(
    b: &mut FunctionBuilder,
    var: Option<Variable>,
    io: &FieldIo,
    obj: Value,
    slow: Block,
) -> Value {
    if io.trusted_instance {
        return emit::trusted_instance_payload(b, obj);
    }
    let Some(var) = var else {
        return emit::emit_instance_payload(b, obj, &io.helpers.array_layout, slow);
    };
    let cached = b.use_var(var);
    let ready = b.create_block();
    b.append_block_param(ready, types::I64);
    let miss = b.create_block();
    let hit = b.ins().icmp_imm_u(IntCC::NotEqual, cached, 0);
    b.ins().brif(hit, ready, &[cached.into()], miss, &[]);
    b.switch_to_block(miss);
    let base = emit::emit_instance_payload(b, obj, &io.helpers.array_layout, slow);
    b.def_var(var, base);
    b.ins().jump(ready, &[base.into()]);
    b.switch_to_block(ready);
    b.block_params(ready)[0]
}

pub(crate) fn load_compact(
    b: &mut FunctionBuilder,
    io: &FieldIo,
    instance_var: Option<Variable>,
    obj: Value,
    offset: u32,
    tag: Option<vn_core::FieldKind>,
    slot: usize,
) -> Value {
    let slow = cold_block(b);
    let cont = b.create_block();
    b.append_block_param(cont, types::I128);

    let data_base = cached_base(b, instance_var, io, obj, slow);
    let off = offset as i32;
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let pair = match TypeLayout::of_field(tag).repr {
        ScalarRepr::Bool => {
            let b8 = b.ins().load(types::I8, m, data_base, off);
            let v = b.ins().uextend(types::I64, b8);
            emit::box_bool(b, v)
        }
        ScalarRepr::NullableBool => {
            let b8 = b.ins().load(types::I8, m, data_base, off);
            emit::box_niche(b, b8, i64::from(COMPACT_BOOL_NULL), KIND_BOOL)
        }
        ScalarRepr::Char => {
            let v = b.ins().uload32(m, data_base, off);
            emit::box_char(b, v)
        }
        ScalarRepr::NullableChar => {
            let v = b.ins().uload32(m, data_base, off);
            emit::box_niche(b, v, i64::from(COMPACT_CHAR_NULL), KIND_CHAR)
        }
        ScalarRepr::I64 => {
            let v = b.ins().load(types::I64, m, data_base, off);
            emit::box_int(b, v)
        }
        ScalarRepr::U64 => {
            let v = b.ins().load(types::I64, m, data_base, off);
            emit::box_u64(b, v)
        }
        ScalarRepr::F64 => {
            let f = b.ins().load(types::F64, m, data_base, off);
            emit::box_f64(b, f)
        }
        ScalarRepr::F32 => {
            let narrow = b.ins().load(types::F32, m, data_base, off);
            let wide = b.ins().fpromote(types::F64, narrow);
            emit::box_f32(b, wide)
        }
        ScalarRepr::NullableF32 => {
            let v = b.ins().load(types::I64, m, data_base, off);
            emit::box_niche(b, v, COMPACT_F32_NULL as i64, KIND_F32)
        }
        ScalarRepr::Narrow(width) => {
            let v = emit::load_narrow(b, m, data_base, off, width);
            emit::box_int(b, v)
        }
        ScalarRepr::NullableNarrow(_) => {
            let v = b.ins().load(types::I64, m, data_base, off);
            emit::box_niche(b, v, COMPACT_NARROW_NULL, KIND_INT)
        }
        ScalarRepr::Variant => {
            let v = b.ins().load(types::I64, m, data_base, off);
            emit::box_niche(b, v, COMPACT_VARIANT_NULL as i64, KIND_ENUM)
        }
        ScalarRepr::Ref => {
            let raw = b.ins().load(types::I64, m, data_base, off);
            let is_null = b
                .ins()
                .icmp_imm_u(IntCC::Equal, raw, COMPACT_REF_NULL as i64);
            let null_tag = b.ins().iconst(types::I64, KIND_NULL as i64);
            let heap_tag = b.ins().iconst(types::I64, KIND_HEAP as i64);
            let zero = b.ins().iconst(types::I64, 0);
            let tag_v = b.ins().select(is_null, null_tag, heap_tag);
            let payload = b.ins().select(is_null, zero, raw);
            b.ins().iconcat(tag_v, payload)
        }
        ScalarRepr::Boxed => b.ins().load(types::I128, m, data_base, off),
    };
    b.ins().jump(cont, &[pair.into()]);

    b.switch_to_block(slow);
    let (obj_tag, obj_payload) = b.ins().isplit(obj);
    let slot_v = b.ins().iconst(types::I64, slot as i64);
    call_checked_void(
        b,
        io,
        io.helpers.get_fixed_field,
        &[io.exec_ctx, obj_tag, obj_payload, slot_v],
    );
    let res = crate::clif::emit::load_native_result(b, io.helpers, io.exec_ctx);
    b.ins().jump(cont, &[res.into()]);

    b.switch_to_block(cont);
    b.block_params(cont)[0]
}
