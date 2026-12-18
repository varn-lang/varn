use super::*;

pub(super) trait ElemCodegen {
    fn scale(self) -> i64;
    fn load(self, b: &mut FunctionBuilder, addr: Value) -> Value;
    fn store(self, b: &mut FunctionBuilder, v: Value, addr: Value);
    fn clif_ty(self) -> types::Type;
    fn unbox_elem(self, b: &mut FunctionBuilder, v: Value) -> Value;
    fn box_elem(self, b: &mut FunctionBuilder, v: Value) -> Value;
}

impl ElemCodegen for ArrayStorage {
    fn scale(self) -> i64 {
        i64::from(self.elem_shift())
    }

    fn load(self, b: &mut FunctionBuilder, addr: Value) -> Value {
        let m = cranelift_codegen::ir::MemFlagsData::trusted();
        match self {
            ArrayStorage::Bool | ArrayStorage::U8 => b.ins().uload8(types::I64, m, addr, 0),
            ArrayStorage::I8 => b.ins().sload8(types::I64, m, addr, 0),
            ArrayStorage::U16 => b.ins().uload16(types::I64, m, addr, 0),
            ArrayStorage::I16 => b.ins().sload16(types::I64, m, addr, 0),
            ArrayStorage::Char | ArrayStorage::U32 => b.ins().uload32(m, addr, 0),
            ArrayStorage::I32 => b.ins().sload32(m, addr, 0),
            ArrayStorage::F32 => {
                let narrow = b.ins().load(types::F32, m, addr, 0);
                b.ins().fpromote(types::F64, narrow)
            }
            ArrayStorage::Ref => {
                let raw = b.ins().load(types::I64, m, addr, 0);
                let tag = b.ins().iconst(types::I64, KIND_HEAP as i64);
                b.ins().iconcat(tag, raw)
            }
            ArrayStorage::Int | ArrayStorage::U64 | ArrayStorage::Float | ArrayStorage::Boxed => {
                b.ins().load(self.clif_ty(), m, addr, 0)
            }
        }
    }

    fn store(self, b: &mut FunctionBuilder, v: Value, addr: Value) {
        let m = cranelift_codegen::ir::MemFlagsData::trusted();
        match self {
            ArrayStorage::Bool | ArrayStorage::I8 | ArrayStorage::U8 => {
                b.ins().istore8(m, v, addr, 0);
            }
            ArrayStorage::I16 | ArrayStorage::U16 => {
                b.ins().istore16(m, v, addr, 0);
            }
            ArrayStorage::Char | ArrayStorage::I32 | ArrayStorage::U32 => {
                b.ins().istore32(m, v, addr, 0);
            }
            ArrayStorage::F32 => {
                let narrow = b.ins().fdemote(types::F32, v);
                b.ins().store(m, narrow, addr, 0);
            }
            ArrayStorage::Ref => {
                let raw = if b.func.dfg.value_type(v) == types::I128 {
                    b.ins().isplit(v).1
                } else {
                    v
                };
                b.ins().store(m, raw, addr, 0);
            }
            ArrayStorage::Int | ArrayStorage::U64 | ArrayStorage::Float | ArrayStorage::Boxed => {
                b.ins().store(m, v, addr, 0);
            }
        }
    }

    fn clif_ty(self) -> types::Type {
        match self.widened() {
            ArrayStorage::Int | ArrayStorage::U64 | ArrayStorage::Char | ArrayStorage::Bool => {
                types::I64
            }
            ArrayStorage::Float => types::F64,
            ArrayStorage::Ref | ArrayStorage::Boxed => types::I128,
            ArrayStorage::I8
            | ArrayStorage::U8
            | ArrayStorage::I16
            | ArrayStorage::U16
            | ArrayStorage::I32
            | ArrayStorage::U32
            | ArrayStorage::F32 => unreachable!("widened storage is never narrow"),
        }
    }

    fn unbox_elem(self, b: &mut FunctionBuilder, v: Value) -> Value {
        match self {
            ArrayStorage::Int
            | ArrayStorage::I8
            | ArrayStorage::U8
            | ArrayStorage::I16
            | ArrayStorage::U16
            | ArrayStorage::I32
            | ArrayStorage::U32
            | ArrayStorage::U64 => unbox_int(b, v),
            ArrayStorage::Float | ArrayStorage::F32 => unbox_f64_coerce(b, v),
            ArrayStorage::Char => unbox_char(b, v),
            ArrayStorage::Bool => unbox_bool(b, v),
            ArrayStorage::Ref | ArrayStorage::Boxed => v,
        }
    }

    fn box_elem(self, b: &mut FunctionBuilder, v: Value) -> Value {
        match self {
            ArrayStorage::Int
            | ArrayStorage::I8
            | ArrayStorage::U8
            | ArrayStorage::I16
            | ArrayStorage::U16
            | ArrayStorage::I32
            | ArrayStorage::U32 => box_int(b, v),
            ArrayStorage::U64 => box_u64(b, v),
            ArrayStorage::Float | ArrayStorage::F32 => box_f64(b, v),
            ArrayStorage::Char => box_char(b, v),
            ArrayStorage::Bool => box_bool(b, v),
            ArrayStorage::Ref => {
                if b.func.dfg.value_type(v) == types::I128 {
                    v
                } else {
                    let tag = b.ins().iconst(types::I64, KIND_HEAP as i64);
                    b.ins().iconcat(tag, v)
                }
            }
            ArrayStorage::Boxed => v,
        }
    }
}

pub(super) fn unadopted_arm(
    b: &mut FunctionBuilder,
    storage: ArrayStorage,
    disc: Value,
    key: Value,
    data: Value,
    next: impl FnOnce(&mut FunctionBuilder, ArrayStorage, Value),
) {
    if !storage.is_narrow() {
        return;
    }
    let wide = storage.widened();
    let is_wide = b
        .ins()
        .icmp_imm_u(IntCC::Equal, disc, i64::from(wide.bits()));
    let wide_arm = b.create_block();
    let rest = b.create_block();
    b.ins().brif(is_wide, wide_arm, &[], rest, &[]);
    b.switch_to_block(wide_arm);
    let off = b.ins().ishl_imm_u(key, wide.scale());
    let addr = b.ins().iadd(data, off);
    next(b, wide, addr);
    b.switch_to_block(rest);
}
