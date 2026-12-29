use super::*;

pub(in crate::clif) fn retag_raw_return(
    b: &mut FunctionBuilder,
    raw_res: cranelift_codegen::ir::Value,
    return_kind: SlotKind,
) -> cranelift_codegen::ir::Value {
    match return_kind {
        SlotKind::Int => box_int(b, raw_res),
        SlotKind::U64 => box_u64(b, raw_res),
        SlotKind::Float => box_f64(b, raw_res),
        SlotKind::F32 => box_f32(b, raw_res),
        SlotKind::Bool => box_bool(b, raw_res),
        SlotKind::Char => box_char(b, raw_res),
        SlotKind::Variant => box_variant(b, raw_res),
        SlotKind::Str | SlotKind::Ref | SlotKind::Dynamic => raw_res,
    }
}

pub(in crate::clif) fn call_helper(
    b: &mut FunctionBuilder,
    cc: cranelift_codegen::isa::CallConv,
    helper: usize,
    args: &[cranelift_codegen::ir::Value],
) -> cranelift_codegen::ir::Value {
    let mut sig = Signature::new(cc);
    for _ in 0..args.len() {
        sig.params.push(AbiParam::new(types::I64));
    }
    sig.returns.push(AbiParam::new(types::I64));
    let sig_ref = b.import_signature(sig);
    let ptr = crate::clif::reloc::helper_value(b, helper);
    let call = b.ins().call_indirect(sig_ref, ptr, args);
    b.inst_results(call)[0]
}

pub(in crate::clif) fn mark_cold(b: &mut FunctionBuilder, block: cranelift_codegen::ir::Block) {
    b.set_cold_block(block);
}

pub(in crate::clif) fn cold_block(b: &mut FunctionBuilder) -> cranelift_codegen::ir::Block {
    let block = b.create_block();
    mark_cold(b, block);
    block
}

pub(in crate::clif) fn call_helper_f64(
    b: &mut FunctionBuilder,
    cc: cranelift_codegen::isa::CallConv,
    helper: usize,
    args: &[cranelift_codegen::ir::Value],
) -> cranelift_codegen::ir::Value {
    let mut sig = Signature::new(cc);
    for _ in 0..args.len() {
        sig.params.push(AbiParam::new(types::F64));
    }
    sig.returns.push(AbiParam::new(types::F64));
    let sig_ref = b.import_signature(sig);
    let ptr = crate::clif::reloc::helper_value(b, helper);
    let call = b.ins().call_indirect(sig_ref, ptr, args);
    b.inst_results(call)[0]
}

pub(in crate::clif) fn call_helper_void(
    b: &mut FunctionBuilder,
    cc: cranelift_codegen::isa::CallConv,
    helper: usize,
    args: &[cranelift_codegen::ir::Value],
) {
    let mut sig = Signature::new(cc);
    for _ in 0..args.len() {
        sig.params.push(AbiParam::new(types::I64));
    }
    let sig_ref = b.import_signature(sig);
    let ptr = crate::clif::reloc::helper_value(b, helper);
    b.ins().call_indirect(sig_ref, ptr, args);
}

fn in_cold_block(b: &FunctionBuilder) -> bool {
    b.current_block()
        .is_some_and(|block| b.func.layout.is_cold(block))
}

pub(in crate::clif) fn following_block(b: &mut FunctionBuilder) -> cranelift_codegen::ir::Block {
    if in_cold_block(b) {
        cold_block(b)
    } else {
        b.create_block()
    }
}

pub(in crate::clif) fn emit_array_payload(
    b: &mut FunctionBuilder,
    obj: cranelift_codegen::ir::Value,
    lay: &vn_jit_image::JitArrayLayout,
    slow: cranelift_codegen::ir::Block,
) -> cranelift_codegen::ir::Value {
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let (obj_tag, obj_payload) = if b.func.dfg.value_type(obj) == types::I128 {
        b.ins().isplit(obj)
    } else {
        (b.ins().iconst(types::I64, HEAP_KIND), obj)
    };
    let tag = b.ins().band_imm_u(obj_tag, KIND_MASK);
    let is_heap = b.ins().icmp_imm_u(IntCC::Equal, tag, HEAP_KIND);
    let chk = b.create_block();
    b.ins().brif(is_heap, chk, &[], slow, &[]);
    b.switch_to_block(chk);

    let slot = obj_payload;
    let tagb = b.ins().uload8(types::I64, m, slot, lay.kind_off as i32);
    let is_arr = b.ins().icmp_imm_u(IntCC::Equal, tagb, lay.array_tag as i64);
    let is_tuple = b.ins().icmp_imm_u(IntCC::Equal, tagb, lay.tuple_tag as i64);
    let indexable = b.ins().bor(is_arr, is_tuple);
    let ok = b.create_block();
    b.ins().brif(indexable, ok, &[], slow, &[]);
    b.switch_to_block(ok);
    load_array_payload(b, slot, lay)
}

pub(in crate::clif) fn trusted_array_payload(
    b: &mut FunctionBuilder,
    obj: cranelift_codegen::ir::Value,
    lay: &vn_jit_image::JitArrayLayout,
) -> cranelift_codegen::ir::Value {
    let (_, slot) = b.ins().isplit(obj);
    load_array_payload(b, slot, lay)
}

fn load_array_payload(
    b: &mut FunctionBuilder,
    slot: cranelift_codegen::ir::Value,
    lay: &vn_jit_image::JitArrayLayout,
) -> cranelift_codegen::ir::Value {
    b.ins().load(
        types::I64,
        cranelift_codegen::ir::MemFlagsData::trusted(),
        slot,
        lay.payload_off as i32,
    )
}

pub(in crate::clif) fn array_disc(
    b: &mut FunctionBuilder,
    payload: cranelift_codegen::ir::Value,
    lay: &vn_jit_image::JitArrayLayout,
) -> cranelift_codegen::ir::Value {
    b.ins().uload8(
        types::I64,
        cranelift_codegen::ir::MemFlagsData::trusted(),
        payload,
        lay.disc_off as i32,
    )
}

pub(in crate::clif) fn unbox_int(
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

#[derive(Clone, Copy)]
pub(crate) enum Site {
    Framed {
        offset: usize,
        ip: u32,
    },
    Unframed {
        closure: RunningClosure,
        ip: u32,
        caller: usize,
        args_offset: usize,
    },
}

#[derive(Clone, Copy)]
pub(crate) enum RunningClosure {
    Param(cranelift_codegen::ir::Value),
    Noted { offset: usize },
}

impl RunningClosure {
    pub(crate) fn value(
        self,
        b: &mut FunctionBuilder,
        exec_ctx: cranelift_codegen::ir::Value,
    ) -> cranelift_codegen::ir::Value {
        match self {
            RunningClosure::Param(closure) => closure,
            RunningClosure::Noted { offset } => b.ins().load(
                types::I64,
                cranelift_codegen::ir::MemFlagsData::trusted(),
                exec_ctx,
                offset as i32,
            ),
        }
    }
}

pub(crate) fn note_ip(
    b: &mut FunctionBuilder,
    exec_ctx: cranelift_codegen::ir::Value,
    offset: usize,
    ip: u32,
) {
    let at = b.ins().iconst(types::I64, i64::from(ip));
    b.ins().store(
        cranelift_codegen::ir::MemFlagsData::trusted(),
        at,
        exec_ctx,
        offset as i32,
    );
}

pub(crate) fn call_from_site(
    b: &mut FunctionBuilder,
    cc: cranelift_codegen::isa::CallConv,
    exec_ctx: cranelift_codegen::ir::Value,
    site: Option<&Site>,
    helper: usize,
    given: &[cranelift_codegen::ir::Value],
) -> cranelift_codegen::ir::Value {
    match site {
        None => {}
        Some(Site::Framed { offset, ip }) => note_ip(b, exec_ctx, *offset, *ip),
        Some(Site::Unframed {
            closure,
            ip,
            caller,
            args_offset,
        }) => {
            assert!(
                given.len() <= vn_jit_image::UNFRAMED_ARGS,
                "a function without a frame passes more arguments than the context holds"
            );
            for (at, value) in given.iter().enumerate() {
                let offset = args_offset + at * std::mem::size_of::<u64>();
                b.ins().store(
                    cranelift_codegen::ir::MemFlagsData::trusted(),
                    *value,
                    exec_ctx,
                    offset as i32,
                );
            }
            let closure = closure.value(b, exec_ctx);
            let at = b.ins().iconst(types::I64, i64::from(*ip));
            let target = crate::clif::reloc::helper_value(b, helper);
            return call_helper(b, cc, *caller, &[exec_ctx, closure, at, target]);
        }
    }
    let mut args = vec![exec_ctx];
    args.extend_from_slice(given);
    call_helper(b, cc, helper, &args)
}

pub(in crate::clif) fn guard_overflow(
    b: &mut FunctionBuilder,
    cc: cranelift_codegen::isa::CallConv,
    exec_ctx: cranelift_codegen::ir::Value,
    helper: usize,
    r: cranelift_codegen::ir::Value,
    overflow: cranelift_codegen::ir::Value,
    operands: impl FnOnce(
        &mut FunctionBuilder,
    ) -> (cranelift_codegen::ir::Value, cranelift_codegen::ir::Value),
    error_flag_offset: i32,
    native_result_offset: i32,
    landing: Option<cranelift_codegen::ir::Block>,
    err_ret: Option<cranelift_codegen::ir::Block>,
    site: Option<&Site>,
    unwind: impl FnOnce(&mut FunctionBuilder),
) -> cranelift_codegen::ir::Value {
    let raise = cold_block(b);
    let cont = b.create_block();
    b.ins().brif(overflow, raise, &[], cont, &[]);

    b.switch_to_block(raise);
    unwind(b);
    let (lhs, rhs) = operands(b);
    let ba = box_int(b, lhs);
    let bb = box_int(b, rhs);
    let (a_tag, a_payload) = b.ins().isplit(ba);
    let (b_tag, b_payload) = b.ins().isplit(bb);
    raise_and_leave(
        b,
        cc,
        exec_ctx,
        helper,
        &[a_tag, a_payload, b_tag, b_payload],
        error_flag_offset,
        native_result_offset,
        landing,
        err_ret,
        site,
    );

    b.switch_to_block(cont);
    r
}

#[allow(clippy::too_many_arguments)]
pub(in crate::clif) fn raise_and_leave(
    b: &mut FunctionBuilder,
    cc: cranelift_codegen::isa::CallConv,
    exec_ctx: cranelift_codegen::ir::Value,
    helper: usize,
    args: &[cranelift_codegen::ir::Value],
    error_flag_offset: i32,
    native_result_offset: i32,
    landing: Option<cranelift_codegen::ir::Block>,
    err_ret: Option<cranelift_codegen::ir::Block>,
    site: Option<&Site>,
) {
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let zero = b.ins().iconst(types::I64, 0);
    b.ins().store(m, zero, exec_ctx, error_flag_offset);
    call_from_site(b, cc, exec_ctx, site, helper, args);
    let flag = b.ins().load(types::I64, m, exec_ctx, error_flag_offset);
    let silent = cold_block(b);
    let raised = cold_block(b);
    b.ins().brif(flag, raised, &[], silent, &[]);

    b.switch_to_block(silent);
    b.ins()
        .trap(cranelift_codegen::ir::TrapCode::unwrap_user(1));

    b.switch_to_block(raised);
    match (landing, err_ret) {
        (Some(target), _) => {
            let thrown = b.ins().load(types::I128, m, exec_ctx, native_result_offset);
            b.declare_value_needs_stack_map(thrown);
            b.ins().store(m, zero, exec_ctx, error_flag_offset);
            b.ins().jump(target, &[thrown.into()]);
        }
        (None, Some(exit)) => {
            b.ins().jump(exit, &[]);
        }
        (None, None) => {
            b.ins()
                .trap(cranelift_codegen::ir::TrapCode::unwrap_user(1));
        }
    }
}

pub(in crate::clif) fn emit_instance_payload(
    b: &mut FunctionBuilder,
    obj: cranelift_codegen::ir::Value,
    alay: &vn_jit_image::JitArrayLayout,
    invalid: cranelift_codegen::ir::Block,
) -> cranelift_codegen::ir::Value {
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let (obj_tag, obj_payload) = if b.func.dfg.value_type(obj) == types::I128 {
        b.ins().isplit(obj)
    } else {
        (b.ins().iconst(types::I64, HEAP_KIND), obj)
    };
    let tag = b.ins().band_imm_u(obj_tag, KIND_MASK);
    let is_heap = b.ins().icmp_imm_u(IntCC::Equal, tag, HEAP_KIND);
    let chk = b.create_block();
    b.ins().brif(is_heap, chk, &[], invalid, &[]);
    b.switch_to_block(chk);

    let kind = b
        .ins()
        .uload8(types::I64, m, obj_payload, alay.kind_off as i32);
    let is_inst = b.ins().icmp_imm_u(
        IntCC::Equal,
        kind,
        vn_types::cell::CELL_KIND_INSTANCE as i64,
    );
    let ok = b.create_block();
    b.ins().brif(is_inst, ok, &[], invalid, &[]);
    b.switch_to_block(ok);
    b.ins().iadd_imm_u(
        obj_payload,
        (vn_types::cell::INST_CELL_DATA_OFF + vn_types::INST_PAYLOAD_OFF) as i64,
    )
}

pub(in crate::clif) fn is_past_the_barrier(
    b: &mut FunctionBuilder,
    addr: cranelift_codegen::ir::Value,
    alay: &vn_jit_image::JitArrayLayout,
) -> cranelift_codegen::ir::Value {
    let m = cranelift_codegen::ir::MemFlagsData::trusted();
    let header = b.ins().uload8(types::I64, m, addr, alay.state_off as i32);
    let state = b.ins().band_imm_u(header, alay.state_mask as i64);
    b.ins().icmp_imm_u(
        IntCC::UnsignedGreaterThanOrEqual,
        state,
        alay.remembered_state as i64,
    )
}

pub(in crate::clif) fn trusted_instance_payload(
    b: &mut FunctionBuilder,
    obj: cranelift_codegen::ir::Value,
) -> cranelift_codegen::ir::Value {
    let obj_payload = if b.func.dfg.value_type(obj) == types::I128 {
        b.ins().isplit(obj).1
    } else {
        obj
    };
    b.ins().iadd_imm_u(
        obj_payload,
        (vn_types::cell::INST_CELL_DATA_OFF + vn_types::INST_PAYLOAD_OFF) as i64,
    )
}
