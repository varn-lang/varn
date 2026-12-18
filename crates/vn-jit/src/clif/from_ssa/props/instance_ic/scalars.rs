use super::*;

pub(super) fn emit_scalar_read(
    b: &mut FunctionBuilder,
    access: Value,
    addr: Value,
    merge: Block,
    slow: Block,
) {
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let reprs = [
        ScalarRepr::I64,
        ScalarRepr::U64,
        ScalarRepr::F64,
        ScalarRepr::F32,
        ScalarRepr::NullableF32,
        ScalarRepr::Narrow(vn_core::IntKind::I8),
        ScalarRepr::NullableNarrow(vn_core::IntKind::I8),
        ScalarRepr::Narrow(vn_core::IntKind::I16),
        ScalarRepr::NullableNarrow(vn_core::IntKind::I16),
        ScalarRepr::Narrow(vn_core::IntKind::I32),
        ScalarRepr::NullableNarrow(vn_core::IntKind::I32),
        ScalarRepr::Narrow(vn_core::IntKind::U8),
        ScalarRepr::NullableNarrow(vn_core::IntKind::U8),
        ScalarRepr::Narrow(vn_core::IntKind::U16),
        ScalarRepr::NullableNarrow(vn_core::IntKind::U16),
        ScalarRepr::Narrow(vn_core::IntKind::U32),
        ScalarRepr::NullableNarrow(vn_core::IntKind::U32),
        ScalarRepr::Bool,
        ScalarRepr::NullableBool,
        ScalarRepr::Char,
        ScalarRepr::NullableChar,
        ScalarRepr::Variant,
        ScalarRepr::Ref,
        ScalarRepr::Boxed,
    ];
    let mut next = b.create_block();
    b.ins().jump(next, &[]);
    for repr in reprs {
        b.switch_to_block(next);
        next = b.create_block();
        let read = b.create_block();
        let is_repr = b
            .ins()
            .icmp_imm_u(IntCC::Equal, access, i64::from(repr.ic_code()));
        b.ins().brif(is_repr, read, &[], next, &[]);
        b.switch_to_block(read);
        let boxed = match repr {
            ScalarRepr::I64 => {
                let v = b.ins().load(types::I64, m, addr, 0);
                box_int(b, v)
            }
            ScalarRepr::U64 => {
                let v = b.ins().load(types::I64, m, addr, 0);
                crate::clif::emit::box_u64(b, v)
            }
            ScalarRepr::F64 => {
                let f = b.ins().load(types::F64, m, addr, 0);
                box_f64(b, f)
            }
            ScalarRepr::Narrow(width) => {
                let v = crate::clif::emit::load_narrow(b, m, addr, 0, width);
                box_int(b, v)
            }
            ScalarRepr::NullableNarrow(_) => {
                let v = b.ins().load(types::I64, m, addr, 0);
                box_niche(b, v, COMPACT_NARROW_NULL, vn_types::vm_value::KIND_INT)
            }
            ScalarRepr::F32 => {
                let narrow = b.ins().load(types::F32, m, addr, 0);
                let wide = b.ins().fpromote(types::F64, narrow);
                crate::clif::emit::box_f32(b, wide)
            }
            ScalarRepr::NullableF32 => {
                let v = b.ins().load(types::I64, m, addr, 0);
                box_niche(b, v, COMPACT_F32_NULL as i64, vn_types::vm_value::KIND_F32)
            }
            ScalarRepr::Bool => {
                let b8 = b.ins().load(types::I8, m, addr, 0);
                let v = b.ins().uextend(types::I64, b8);
                box_bool(b, v)
            }
            ScalarRepr::NullableBool => {
                let b8 = b.ins().load(types::I8, m, addr, 0);
                box_niche(
                    b,
                    b8,
                    i64::from(COMPACT_BOOL_NULL),
                    vn_types::vm_value::KIND_BOOL,
                )
            }
            ScalarRepr::Char => {
                let v = b.ins().uload32(m, addr, 0);
                crate::clif::emit::box_char(b, v)
            }
            ScalarRepr::NullableChar => {
                let v = b.ins().uload32(m, addr, 0);
                box_niche(
                    b,
                    v,
                    i64::from(COMPACT_CHAR_NULL),
                    vn_types::vm_value::KIND_CHAR,
                )
            }
            ScalarRepr::Variant => {
                let v = b.ins().load(types::I64, m, addr, 0);
                box_niche(
                    b,
                    v,
                    COMPACT_VARIANT_NULL as i64,
                    vn_types::vm_value::KIND_ENUM,
                )
            }
            ScalarRepr::Ref => {
                let raw = b.ins().load(types::I64, m, addr, 0);
                let is_null = b
                    .ins()
                    .icmp_imm_u(IntCC::Equal, raw, COMPACT_REF_NULL as i64);
                let null_tag = b.ins().iconst(types::I64, KIND_NULL as i64);
                let heap_tag = b.ins().iconst(types::I64, KIND_HEAP as i64);
                let zero = b.ins().iconst(types::I64, 0);
                let tag = b.ins().select(is_null, null_tag, heap_tag);
                let payload = b.ins().select(is_null, zero, raw);
                b.ins().iconcat(tag, payload)
            }
            ScalarRepr::Boxed => b.ins().load(types::I128, m, addr, 0),
        };
        b.ins().jump(merge, &[boxed.into()]);
    }
    b.switch_to_block(next);
    b.ins().jump(slow, &[]);
}

pub(super) fn emit_scalar_write(
    b: &mut FunctionBuilder,
    access: Value,
    addr: Value,
    value: Value,
    value_kind: Value,
    value_payload: Value,
    young: Value,
    cont: Block,
    slow: Block,
) {
    use vn_types::vm_value::{KIND_BOOL, KIND_CHAR, KIND_F32, KIND_FLOAT, KIND_INT, KIND_U64};
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let reprs = [
        ScalarRepr::I64,
        ScalarRepr::U64,
        ScalarRepr::F64,
        ScalarRepr::F32,
        ScalarRepr::NullableF32,
        ScalarRepr::Narrow(vn_core::IntKind::I8),
        ScalarRepr::NullableNarrow(vn_core::IntKind::I8),
        ScalarRepr::Narrow(vn_core::IntKind::I16),
        ScalarRepr::NullableNarrow(vn_core::IntKind::I16),
        ScalarRepr::Narrow(vn_core::IntKind::I32),
        ScalarRepr::NullableNarrow(vn_core::IntKind::I32),
        ScalarRepr::Narrow(vn_core::IntKind::U8),
        ScalarRepr::NullableNarrow(vn_core::IntKind::U8),
        ScalarRepr::Narrow(vn_core::IntKind::U16),
        ScalarRepr::NullableNarrow(vn_core::IntKind::U16),
        ScalarRepr::Narrow(vn_core::IntKind::U32),
        ScalarRepr::NullableNarrow(vn_core::IntKind::U32),
        ScalarRepr::Bool,
        ScalarRepr::NullableBool,
        ScalarRepr::Char,
        ScalarRepr::NullableChar,
        ScalarRepr::Variant,
        ScalarRepr::Ref,
        ScalarRepr::Boxed,
    ];
    let mut next = b.create_block();
    b.ins().jump(next, &[]);
    for repr in reprs {
        b.switch_to_block(next);
        next = b.create_block();
        let write = b.create_block();
        let is_repr = b
            .ins()
            .icmp_imm_u(IntCC::Equal, access, i64::from(repr.ic_code()));
        b.ins().brif(is_repr, write, &[], next, &[]);
        b.switch_to_block(write);
        match repr {
            ScalarRepr::I64
            | ScalarRepr::U64
            | ScalarRepr::F64
            | ScalarRepr::F32
            | ScalarRepr::Bool
            | ScalarRepr::Char => {
                let want = match repr {
                    ScalarRepr::I64 => KIND_INT,
                    ScalarRepr::U64 => KIND_U64,
                    ScalarRepr::F64 => KIND_FLOAT,
                    ScalarRepr::F32 => KIND_F32,
                    ScalarRepr::Bool => KIND_BOOL,
                    ScalarRepr::Char => KIND_CHAR,
                    ScalarRepr::NullableBool
                    | ScalarRepr::NullableChar
                    | ScalarRepr::NullableF32
                    | ScalarRepr::Variant
                    | ScalarRepr::Ref
                    | ScalarRepr::Boxed
                    | ScalarRepr::Narrow(_)
                    | ScalarRepr::NullableNarrow(_) => {
                        unreachable!("the enclosing arm only admits scalar reprs")
                    }
                };
                let kind_ok = b.ins().icmp_imm_u(IntCC::Equal, value_kind, want as i64);
                let store = b.create_block();
                b.ins().brif(kind_ok, store, &[], slow, &[]);
                b.switch_to_block(store);
                if repr == ScalarRepr::Bool {
                    let byte = b.ins().ireduce(types::I8, value_payload);
                    b.ins().store(m, byte, addr, 0);
                } else if repr == ScalarRepr::Char {
                    b.ins().istore32(m, value_payload, addr, 0);
                } else if repr == ScalarRepr::F32 {
                    let wide = b.ins().bitcast(
                        types::F64,
                        cranelift_codegen::ir::MemFlagsData::new(),
                        value_payload,
                    );
                    let narrow = b.ins().fdemote(types::F32, wide);
                    b.ins().store(m, narrow, addr, 0);
                } else {
                    b.ins().store(m, value_payload, addr, 0);
                }
                b.ins().jump(cont, &[]);
            }
            ScalarRepr::NullableF32 => {
                let is_null = b
                    .ins()
                    .icmp_imm_u(IntCC::Equal, value_kind, KIND_NULL as i64);
                let is_f32 = b
                    .ins()
                    .icmp_imm_u(IntCC::Equal, value_kind, KIND_F32 as i64);
                let ok = b.ins().bor(is_null, is_f32);
                let store = b.create_block();
                b.ins().brif(ok, store, &[], slow, &[]);
                b.switch_to_block(store);
                let niche = b.ins().iconst(types::I64, COMPACT_F32_NULL as i64);
                let raw = b.ins().select(is_null, niche, value_payload);
                b.ins().store(m, raw, addr, 0);
                b.ins().jump(cont, &[]);
            }
            ScalarRepr::Narrow(width) => {
                let is_int = b
                    .ins()
                    .icmp_imm_u(IntCC::Equal, value_kind, KIND_INT as i64);
                let fits = crate::clif::emit::narrow_fits(b, value_payload, width);
                let ok = b.ins().band(is_int, fits);
                let store = b.create_block();
                b.ins().brif(ok, store, &[], slow, &[]);
                b.switch_to_block(store);
                crate::clif::emit::store_narrow(b, m, value_payload, addr, 0, width);
                b.ins().jump(cont, &[]);
            }
            ScalarRepr::NullableNarrow(width) => {
                let is_null = b
                    .ins()
                    .icmp_imm_u(IntCC::Equal, value_kind, KIND_NULL as i64);
                let is_int = b
                    .ins()
                    .icmp_imm_u(IntCC::Equal, value_kind, KIND_INT as i64);
                let fits = crate::clif::emit::narrow_fits(b, value_payload, width);
                let int_ok = b.ins().band(is_int, fits);
                let ok = b.ins().bor(is_null, int_ok);
                let store = b.create_block();
                b.ins().brif(ok, store, &[], slow, &[]);
                b.switch_to_block(store);
                let niche = b.ins().iconst(types::I64, COMPACT_NARROW_NULL);
                let raw = b.ins().select(is_null, niche, value_payload);
                b.ins().store(m, raw, addr, 0);
                b.ins().jump(cont, &[]);
            }
            ScalarRepr::NullableBool | ScalarRepr::NullableChar | ScalarRepr::Variant => {
                let (want, niche) = match repr {
                    ScalarRepr::NullableBool => (KIND_BOOL, i64::from(COMPACT_BOOL_NULL)),
                    ScalarRepr::Variant => {
                        (vn_types::vm_value::KIND_ENUM, COMPACT_VARIANT_NULL as i64)
                    }
                    ScalarRepr::NullableChar => (KIND_CHAR, i64::from(COMPACT_CHAR_NULL)),
                    ScalarRepr::Bool
                    | ScalarRepr::Char
                    | ScalarRepr::I64
                    | ScalarRepr::U64
                    | ScalarRepr::F64
                    | ScalarRepr::F32
                    | ScalarRepr::NullableF32
                    | ScalarRepr::Narrow(_)
                    | ScalarRepr::NullableNarrow(_)
                    | ScalarRepr::Ref
                    | ScalarRepr::Boxed => {
                        unreachable!("the enclosing arm admits only niche reprs")
                    }
                };
                let is_kind = b.ins().icmp_imm_u(IntCC::Equal, value_kind, want as i64);
                let is_null = b
                    .ins()
                    .icmp_imm_u(IntCC::Equal, value_kind, KIND_NULL as i64);
                let ok = b.ins().bor(is_kind, is_null);
                let store = b.create_block();
                b.ins().brif(ok, store, &[], slow, &[]);
                b.switch_to_block(store);
                let (value_tag, _) = b.ins().isplit(value);
                let raw = unbox_niche(b, value_tag, value_payload, niche);
                match repr {
                    ScalarRepr::NullableBool => {
                        b.ins().istore8(m, raw, addr, 0);
                    }
                    ScalarRepr::Variant => {
                        b.ins().store(m, raw, addr, 0);
                    }
                    ScalarRepr::NullableChar => {
                        b.ins().istore32(m, raw, addr, 0);
                    }
                    ScalarRepr::Bool
                    | ScalarRepr::Char
                    | ScalarRepr::I64
                    | ScalarRepr::U64
                    | ScalarRepr::F64
                    | ScalarRepr::F32
                    | ScalarRepr::NullableF32
                    | ScalarRepr::Narrow(_)
                    | ScalarRepr::NullableNarrow(_)
                    | ScalarRepr::Ref
                    | ScalarRepr::Boxed => {
                        unreachable!("the enclosing arm admits only niche reprs")
                    }
                }
                b.ins().jump(cont, &[]);
            }
            ScalarRepr::Ref => {
                let heap_or_null = b.create_block();
                let is_heap = b
                    .ins()
                    .icmp_imm_u(IntCC::Equal, value_kind, KIND_HEAP as i64);
                let is_null = b
                    .ins()
                    .icmp_imm_u(IntCC::Equal, value_kind, KIND_NULL as i64);
                let ok = b.ins().bor(is_heap, is_null);
                let young_ok = b.ins().bor(young, is_null);
                let both = b.ins().band(ok, young_ok);
                b.ins().brif(both, heap_or_null, &[], slow, &[]);
                b.switch_to_block(heap_or_null);
                let zero = b.ins().iconst(types::I64, COMPACT_REF_NULL as i64);
                let raw = b.ins().select(is_null, zero, value_payload);
                b.ins().store(m, raw, addr, 0);
                b.ins().jump(cont, &[]);
            }
            ScalarRepr::Boxed => {
                let store = b.create_block();
                b.ins().brif(young, store, &[], slow, &[]);
                b.switch_to_block(store);
                b.ins().store(m, value, addr, 0);
                b.ins().jump(cont, &[]);
            }
        }
    }
    b.switch_to_block(next);
    b.ins().jump(slow, &[]);
}
