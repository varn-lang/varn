use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;

use super::heap::boxed_parts;
use super::props::str_idx;
use super::Ctx;

use super::super::emit::box_null;
use vn_types::ssa::ValueId;

pub(super) fn emit_make_class(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<cranelift_codegen::ir::Value>],
    name: &str,
    super_class: Option<ValueId>,
) -> Result<cranelift_codegen::ir::Value, String> {
    let frame = ctx.frame_for("MakeClass")?;
    let name_idx = str_idx(ctx, name)?;
    let (st, sp) = match super_class {
        Some(v) => boxed_parts(b, ctx, values, v)?,
        None => {
            let null = box_null(b);
            b.ins().isplit(null)
        }
    };
    let ectx = frame.exec_ctx;
    let name_v = b.ins().iconst(types::I64, name_idx as i64);
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.make_class,
        &[ectx, frame.closure, st, sp, name_v],
    )?;
    Ok(crate::clif::emit::load_native_result(b, ctx.helpers, ectx))
}

pub(super) fn emit_freeze_class(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<cranelift_codegen::ir::Value>],
    class: ValueId,
) -> Result<(), String> {
    let frame = ctx.frame_for("FreezeClass")?;
    let (ct, cp) = boxed_parts(b, ctx, values, class)?;
    let ectx = frame.exec_ctx;
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.freeze_class,
        &[ectx, ct, cp],
    )?;
    Ok(())
}

pub(super) fn emit_declare_layout(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<cranelift_codegen::ir::Value>],
    class: ValueId,
    layout: &vn_core::layout::ClassLayout,
) -> Result<(), String> {
    let frame = ctx.frame_for("DeclareLayout")?;
    let (ct, cp) = boxed_parts(b, ctx, values, class)?;
    let layout_idx = ctx
        .proto
        .chunk
        .constants
        .iter()
        .position(|e| matches!(e, vn_types::PoolEntry::Layout(l) if l.as_ref() == layout))
        .ok_or("from_mir: class layout not in pool")?;
    let ectx = frame.exec_ctx;
    let idx_v = b.ins().iconst(types::I64, layout_idx as i64);
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.declare_layout,
        &[ectx, frame.closure, ct, cp, idx_v],
    )?;
    Ok(())
}

pub(super) fn emit_define_member(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<cranelift_codegen::ir::Value>],
    class: ValueId,
    name: &str,
    member: ValueId,
    kind: i64,
) -> Result<(), String> {
    let frame = ctx.frame_for("class member op")?;
    let (ct, cp) = boxed_parts(b, ctx, values, class)?;
    let (mt, mp) = boxed_parts(b, ctx, values, member)?;
    let name_idx = str_idx(ctx, name)?;
    let ectx = frame.exec_ctx;

    let slot = b.create_sized_stack_slot(cranelift_codegen::ir::StackSlotData::new(
        cranelift_codegen::ir::StackSlotKind::ExplicitSlot,
        48,
        3,
    ));
    b.ins().stack_store(types::I64, ct, slot, 0);
    b.ins().stack_store(types::I64, cp, slot, 8);
    b.ins().stack_store(types::I64, mt, slot, 16);
    b.ins().stack_store(types::I64, mp, slot, 24);
    let name_v = b.ins().iconst(types::I64, name_idx as i64);
    b.ins().stack_store(types::I64, name_v, slot, 32);
    let kind_v = b.ins().iconst(types::I64, kind);
    b.ins().stack_store(types::I64, kind_v, slot, 40);
    let args = b.ins().stack_addr(types::I64, slot, 0);

    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.class_member_op,
        &[ectx, frame.closure, args],
    )?;
    Ok(())
}

pub(super) fn emit_get_super(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    name: &str,
) -> Result<cranelift_codegen::ir::Value, String> {
    let frame = ctx.frame_for("GetSuper")?;
    frame.base.ok_or(super::NEEDS_ACTIVATION)?;
    let name_idx = str_idx(ctx, name)?;
    let ectx = frame.exec_ctx;
    let name_v = b.ins().iconst(types::I64, name_idx as i64);
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.get_super,
        &[ectx, name_v],
    )?;
    Ok(crate::clif::emit::load_native_result(b, ctx.helpers, ectx))
}

pub(super) fn emit_make_enum_variant(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    def: &vn_types::value::VariantDef,
    class: cranelift_codegen::ir::Value,
) -> Result<cranelift_codegen::ir::Value, String> {
    let frame = ctx.frame_for("MakeEnumVariant")?;
    let def_idx = ctx
        .proto
        .chunk
        .constants
        .iter()
        .position(|e| matches!(e, vn_types::PoolEntry::Variant(d) if d.as_ref() == def))
        .ok_or("from_mir: MakeEnumVariant definition missing from the pool")?;
    let def_v = b.ins().iconst(types::I64, def_idx as i64);
    let (class_tag, class_payload) = b.ins().isplit(class);
    crate::clif::from_mir::exceptions::call_checked(
        b,
        ctx,
        ctx.helpers.make_enum_variant_const,
        &[
            frame.exec_ctx,
            frame.closure,
            def_v,
            class_tag,
            class_payload,
        ],
    )?;
    Ok(crate::clif::emit::load_native_result(
        b,
        ctx.helpers,
        frame.exec_ctx,
    ))
}

pub(super) fn emit_instance_class(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    operand: ValueId,
) -> Result<Value, String> {
    use cranelift_codegen::ir::condcodes::IntCC;
    use cranelift_codegen::ir::{types, MemFlagsData};
    let flags = MemFlagsData::trusted();
    let id_off = (vn_types::cell::INST_CELL_DATA_OFF + vn_types::INST_CLASS_ID_OFF) as i32;
    let (tag, cell) = super::heap::boxed_parts(b, ctx, values, operand)?;
    if ctx.holds_instance(operand) {
        return Ok(b.ins().uload32(flags, cell, id_off));
    }
    let done = b.create_block();
    b.append_block_param(done, types::I64);
    let none = b.ins().iconst(types::I64, vn_types::ssa::NOT_AN_INSTANCE);

    let kind = b.ins().band_imm_u(tag, super::super::emit::KIND_MASK);
    let is_heap = b
        .ins()
        .icmp_imm_u(IntCC::Equal, kind, super::super::emit::HEAP_KIND);
    let on_heap = b.create_block();
    b.ins().brif(is_heap, on_heap, &[], done, &[none.into()]);

    b.switch_to_block(on_heap);
    let cell_kind = b.ins().uload8(
        types::I64,
        flags,
        cell,
        ctx.helpers.array_layout.kind_off as i32,
    );
    let is_instance = b.ins().icmp_imm_u(
        IntCC::Equal,
        cell_kind,
        vn_types::cell::CELL_KIND_INSTANCE as i64,
    );
    let instance = b.create_block();
    b.ins()
        .brif(is_instance, instance, &[], done, &[none.into()]);

    b.switch_to_block(instance);
    let id = b.ins().uload32(flags, cell, id_off);
    b.ins().jump(done, &[id.into()]);

    b.switch_to_block(done);
    Ok(b.block_params(done)[0])
}

pub(super) fn emit_class_identity(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &[Option<Value>],
    operand: ValueId,
) -> Result<Value, String> {
    use cranelift_codegen::ir::condcodes::IntCC;
    use cranelift_codegen::ir::{types, MemFlagsData};
    let flags = MemFlagsData::trusted();
    let layout = ctx.helpers.instance_alloc;
    let (tag, cell) = super::heap::boxed_parts(b, ctx, values, operand)?;
    let done = b.create_block();
    b.append_block_param(done, types::I64);
    let none = b.ins().iconst(types::I64, vn_types::ssa::NOT_A_CLASS);

    let kind = b.ins().band_imm_u(tag, super::super::emit::KIND_MASK);
    let is_heap = b
        .ins()
        .icmp_imm_u(IntCC::Equal, kind, super::super::emit::HEAP_KIND);
    let on_heap = b.create_block();
    b.ins().brif(is_heap, on_heap, &[], done, &[none.into()]);

    b.switch_to_block(on_heap);
    let cell_kind = b.ins().uload8(
        types::I64,
        flags,
        cell,
        ctx.helpers.array_layout.kind_off as i32,
    );
    let is_class = b
        .ins()
        .icmp_imm_u(IntCC::Equal, cell_kind, layout.class_tag as i64);
    let class = b.create_block();
    b.ins().brif(is_class, class, &[], done, &[none.into()]);

    b.switch_to_block(class);
    let class = b
        .ins()
        .load(types::I64, flags, cell, 8 + layout.class_ref_off as i32);
    let id = b.ins().uload32(flags, class, layout.class_id_off as i32);
    b.ins().jump(done, &[id.into()]);

    b.switch_to_block(done);
    Ok(b.block_params(done)[0])
}
