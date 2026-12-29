use super::super::heap::{boxed_value, exec_ctx};
use super::super::store::Out;
use super::super::Ctx;
use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::ssa::SsaSpread;

pub(super) fn array_spread(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    elements: &[SsaSpread],
    storage: vn_core::ArrayStorage,
) -> Result<Option<Option<Out>>, String> {
    ctx.frame_for("extra op")?;
    let r = emit_array_spread(b, ctx, values, elements, storage)?;
    Ok(Some(Some(Out::Boxed(r))))
}

fn emit_array_spread(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    elements: &[SsaSpread],
    storage: vn_core::ArrayStorage,
) -> Result<Value, String> {
    let ectx = exec_ctx(ctx);
    let h = ctx.helpers;
    let slot = b.create_sized_stack_slot(cranelift_codegen::ir::StackSlotData::new(
        cranelift_codegen::ir::StackSlotKind::ExplicitSlot,
        16,
        4,
    ));
    let addr = b.ins().stack_addr(types::I64, slot, 0);
    let zero = b.ins().iconst(types::I64, 0);
    let bits = b.ins().iconst(types::I64, i64::from(storage.bits()));
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        h.build_array_window,
        &[ectx, addr, zero, bits],
    )?;
    let fresh = |b: &mut FunctionBuilder| crate::clif::emit::load_native_result(b, h, ectx);
    for s in elements {
        let arr = fresh(b);
        let (at, ap) = b.ins().isplit(arr);
        let v = boxed_value(b, ctx, values, s.value)?;
        let (vt, vp) = b.ins().isplit(v);
        if s.spread {
            crate::clif::from_mir::exceptions::call_checked(
                b,
                ctx,
                h.array_extend,
                &[ectx, at, ap, vt, vp],
            )?;
        } else {
            crate::clif::from_mir::exceptions::call_checked(
                b,
                ctx,
                h.array_push,
                &[ectx, at, ap, vt, vp],
            )?;
        }
    }
    Ok(fresh(b))
}
