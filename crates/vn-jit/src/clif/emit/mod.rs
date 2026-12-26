use cranelift_codegen::ir::{condcodes::IntCC, types, AbiParam, InstBuilder, Signature};
use cranelift_frontend::FunctionBuilder;
use vn_types::register_meta::SlotKind;

mod branch;
mod payload;

pub(in crate::clif) use branch::*;
pub(in crate::clif) use payload::*;

pub(super) const KIND_MASK: i64 = vn_types::vm_value::KIND_MASK as i64;
pub(super) const HEAP_KIND: i64 = vn_types::vm_value::KIND_HEAP as i64;

#[allow(unused_variables)]
pub(super) fn box_int(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    let tag = b
        .ins()
        .iconst(types::I64, vn_types::vm_value::KIND_INT as i64);
    b.ins().iconcat(tag, v)
}

pub(super) fn box_u64(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    let tag = b
        .ins()
        .iconst(types::I64, vn_types::vm_value::KIND_U64 as i64);
    b.ins().iconcat(tag, v)
}

pub(super) fn box_bool(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    let tag = b
        .ins()
        .iconst(types::I64, vn_types::vm_value::KIND_BOOL as i64);
    let payload = if b.func.dfg.value_type(v) == types::I64 {
        v
    } else {
        b.ins().uextend(types::I64, v)
    };
    b.ins().iconcat(tag, payload)
}

pub(super) fn unbox_bool(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    if b.func.dfg.value_type(v) == types::I128 {
        let (_tag, payload) = b.ins().isplit(v);
        payload
    } else {
        v
    }
}

pub(super) fn box_variant(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    let tag = b
        .ins()
        .iconst(types::I64, vn_types::vm_value::KIND_ENUM as i64);
    b.ins().iconcat(tag, v)
}

pub(super) fn unbox_variant(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    unbox_bool(b, v)
}

pub(super) fn box_char(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    let tag = b
        .ins()
        .iconst(types::I64, vn_types::vm_value::KIND_CHAR as i64);
    let payload = if b.func.dfg.value_type(v) == types::I64 {
        v
    } else {
        b.ins().uextend(types::I64, v)
    };
    b.ins().iconcat(tag, payload)
}

fn narrow_ty(width: vn_core::IntKind) -> cranelift_codegen::ir::Type {
    match width.bits() {
        8 => types::I8,
        16 => types::I16,
        _ => types::I32,
    }
}

pub(super) fn load_narrow(
    b: &mut FunctionBuilder,
    m: cranelift_codegen::ir::MemFlagsData,
    base: cranelift_codegen::ir::Value,
    off: i32,
    width: vn_core::IntKind,
) -> cranelift_codegen::ir::Value {
    let raw = b.ins().load(narrow_ty(width), m, base, off);
    if width.is_signed() {
        b.ins().sextend(types::I64, raw)
    } else {
        b.ins().uextend(types::I64, raw)
    }
}

pub(super) fn store_narrow(
    b: &mut FunctionBuilder,
    m: cranelift_codegen::ir::MemFlagsData,
    value: cranelift_codegen::ir::Value,
    base: cranelift_codegen::ir::Value,
    off: i32,
    width: vn_core::IntKind,
) {
    match width.bits() {
        8 => {
            b.ins().istore8(m, value, base, off);
        }
        16 => {
            b.ins().istore16(m, value, base, off);
        }
        _ => {
            b.ins().istore32(m, value, base, off);
        }
    }
}

pub(super) fn narrow_fits(
    b: &mut FunctionBuilder,
    payload: cranelift_codegen::ir::Value,
    width: vn_core::IntKind,
) -> cranelift_codegen::ir::Value {
    let reduced = b.ins().ireduce(narrow_ty(width), payload);
    let back = if width.is_signed() {
        b.ins().sextend(types::I64, reduced)
    } else {
        b.ins().uextend(types::I64, reduced)
    };
    b.ins().icmp(
        cranelift_codegen::ir::condcodes::IntCC::Equal,
        back,
        payload,
    )
}

pub(super) fn box_niche(
    b: &mut FunctionBuilder,
    raw: cranelift_codegen::ir::Value,
    niche: i64,
    kind: u64,
) -> cranelift_codegen::ir::Value {
    let raw = if b.func.dfg.value_type(raw) == types::I64 {
        raw
    } else {
        b.ins().uextend(types::I64, raw)
    };
    let is_null = b
        .ins()
        .icmp_imm_u(cranelift_codegen::ir::condcodes::IntCC::Equal, raw, niche);
    let null_tag = b
        .ins()
        .iconst(types::I64, vn_types::vm_value::KIND_NULL as i64);
    let kind_tag = b.ins().iconst(types::I64, kind as i64);
    let zero = b.ins().iconst(types::I64, 0);
    let tag = b.ins().select(is_null, null_tag, kind_tag);
    let payload = b.ins().select(is_null, zero, raw);
    b.ins().iconcat(tag, payload)
}

pub(super) fn unbox_niche(
    b: &mut FunctionBuilder,
    value_tag: cranelift_codegen::ir::Value,
    payload: cranelift_codegen::ir::Value,
    niche: i64,
) -> cranelift_codegen::ir::Value {
    let kind = b.ins().band_imm_u(value_tag, KIND_MASK);
    let is_null = b.ins().icmp_imm_u(
        cranelift_codegen::ir::condcodes::IntCC::Equal,
        kind,
        vn_types::vm_value::KIND_NULL as i64,
    );
    let niche = b.ins().iconst(types::I64, niche);
    b.ins().select(is_null, niche, payload)
}

pub(super) fn unbox_char(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    unbox_bool(b, v)
}

pub(super) fn box_f64(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    box_float(b, v, vn_types::vm_value::KIND_FLOAT)
}

pub(super) fn box_f32(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    box_float(b, v, vn_types::vm_value::KIND_F32)
}

fn box_float(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
    kind: u64,
) -> cranelift_codegen::ir::Value {
    let tag = b.ins().iconst(types::I64, kind as i64);
    let payload = b
        .ins()
        .bitcast(types::I64, cranelift_codegen::ir::MemFlagsData::new(), v);
    b.ins().iconcat(tag, payload)
}

pub(super) fn unbox_f64_coerce(
    b: &mut FunctionBuilder,
    v: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    let ty = b.func.dfg.value_type(v);
    if ty == types::F64 {
        v
    } else if ty == types::I128 {
        let (tag, payload) = b.ins().isplit(v);
        let kind = b.ins().band_imm_u(tag, KIND_MASK);
        let is_f64 = b.ins().icmp_imm_u(
            cranelift_codegen::ir::condcodes::IntCC::Equal,
            kind,
            vn_types::vm_value::KIND_FLOAT as i64,
        );
        let is_f32 = b.ins().icmp_imm_u(
            cranelift_codegen::ir::condcodes::IntCC::Equal,
            kind,
            vn_types::vm_value::KIND_F32 as i64,
        );
        let is_float = b.ins().bor(is_f64, is_f32);
        let f_direct = b.ins().bitcast(
            types::F64,
            cranelift_codegen::ir::MemFlagsData::new(),
            payload,
        );
        let f_from_int = b.ins().fcvt_from_sint(types::F64, payload);
        b.ins().select(is_float, f_direct, f_from_int)
    } else if ty == types::I64 {
        b.ins().fcvt_from_sint(types::F64, v)
    } else {
        let ext = b.ins().sextend(types::I64, v);
        b.ins().fcvt_from_sint(types::F64, ext)
    }
}

pub(super) fn meta_is_float(meta: &[vn_types::register_meta::RegisterMeta], r: usize) -> bool {
    meta.get(r)
        .is_some_and(|m| matches!(m.kind, SlotKind::Float | SlotKind::F32))
}

pub(super) fn box_found_index(
    b: &mut FunctionBuilder,
    index: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    let absent = b.ins().icmp_imm_u(
        cranelift_codegen::ir::condcodes::IntCC::SignedLessThan,
        index,
        0,
    );
    let found = box_int(b, index);
    let none = box_null(b);
    b.ins().select(absent, none, found)
}

pub(super) fn box_null(b: &mut FunctionBuilder) -> cranelift_codegen::ir::Value {
    let tag = b
        .ins()
        .iconst(types::I64, vn_types::vm_value::KIND_NULL as i64);
    let zero = b.ins().iconst(types::I64, 0);
    b.ins().iconcat(tag, zero)
}

pub(in crate::clif) fn load_native_result(
    b: &mut FunctionBuilder,
    helpers: &vn_jit_image::JitHelpers,
    exec_ctx: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    b.ins().load(
        types::I128,
        cranelift_codegen::ir::MemFlagsData::trusted(),
        exec_ctx,
        helpers.jit_native_result_offset as i32,
    )
}
