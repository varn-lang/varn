use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::ssa::SsaOp;

use super::super::emit::unbox_int;
use vn_types::Literal;

use super::{
    build_object, classops, globals, heap, load_value, new_array, new_variant, pool, props, text,
    Ctx, Out,
};
use vn_types::ssa::ValueId;

pub(super) fn emit(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    inst: &vn_types::mir::MirInst,
) -> Result<Option<Option<Out>>, String> {
    let Some(op) = inst.op.source() else {
        return Ok(None);
    };
    let dest = inst.dest;
    if let SsaOp::SetIndex {
        object,
        index,
        value,
    } = op
    {
        props::emit_set_index(b, ctx, values, *object, *index, *value)?;
        return Ok(Some(None));
    } else if let SsaOp::MapSetIndex {
        object,
        index,
        value,
    } = op
    {
        super::call::emit_map_set(b, ctx, values, *object, *index, *value)?;
        return Ok(Some(None));
    } else if let SsaOp::ArrayPush { array, value } = op {
        props::emit_array_push(b, ctx, values, *array, *value)?;
        return Ok(Some(None));
    } else if let SsaOp::SetFixedField {
        object,
        value,
        slot,
        offset,
        access,
    } = op
    {
        props::emit_set_fixed_field(b, ctx, values, *object, *value, *slot, *offset, *access)?;
        return Ok(Some(None));
    } else if let SsaOp::SetProperty {
        object,
        value,
        name,
    } = op
    {
        props::emit_set_property(
            b,
            ctx,
            values,
            *object,
            *value,
            props::MemberSite::Named(name),
            inst.cache_slot()?,
        )?;
        return Ok(Some(None));
    } else if let SsaOp::InterfaceSet {
        object,
        value,
        selector,
    } = op
    {
        props::emit_set_property(
            b,
            ctx,
            values,
            *object,
            *value,
            props::MemberSite::Selector(*selector),
            inst.cache_slot()?,
        )?;
        return Ok(Some(None));
    } else if let SsaOp::DeclareLayout { class, layout } = op {
        classops::emit_declare_layout(b, ctx, values, *class, layout)?;
        return Ok(Some(None));
    } else if let SsaOp::FreezeClass { class } = op {
        classops::emit_freeze_class(b, ctx, values, *class)?;
        return Ok(Some(None));
    } else if let SsaOp::DefineMember {
        class,
        name,
        member,
        kind,
    } = op
    {
        classops::emit_define_member(
            b,
            ctx,
            values,
            *class,
            name,
            *member,
            i64::from(kind.wire()),
        )?;
        return Ok(Some(None));
    }

    let v = if let SsaOp::ConstNull = op {
        let tag = b.ins().iconst(
            cranelift_codegen::ir::types::I64,
            vn_types::vm_value::KIND_NULL as i64,
        );
        let payload = b.ins().iconst(cranelift_codegen::ir::types::I64, 0);
        let boxed = b.ins().iconcat(tag, payload);
        Out::Boxed(boxed)
    } else if let SsaOp::ConstStr(s) = op {
        Out::Trusted(pool::literal(
            b,
            ctx,
            "string",
            |l| matches!(l, Literal::Str(t) if t.as_ref() == s.as_ref()),
        )?)
    } else if let SsaOp::ConstChar(c) = op {
        Out::Boxed(pool::literal(
            b,
            ctx,
            "char",
            |l| matches!(l, Literal::Char(x) if x == c),
        )?)
    } else if let SsaOp::ConstBigInt(digits) = op {
        Out::Boxed(pool::literal(
            b,
            ctx,
            "bigint",
            |l| matches!(l, Literal::BigInt(n) if n.to_string() == digits.as_ref()),
        )?)
    } else if let SsaOp::ConstType(desc) = op {
        Out::Boxed(pool::literal(
            b,
            ctx,
            "type",
            |l| matches!(l, Literal::Type(t) if t.as_ref() == desc.as_ref()),
        )?)
    } else if let SsaOp::ConstDecimal(value) = op {
        Out::Boxed(pool::literal(
            b,
            ctx,
            "decimal",
            |l| matches!(l, Literal::Decimal(d) if d.as_bigint_and_scale() == value.as_bigint_and_scale()),
        )?)
    } else if let SsaOp::NewVariant {
        template,
        shared,
        payload,
        ..
    } = op
    {
        Out::Trusted(new_variant::emit(
            b,
            ctx,
            values,
            *template,
            usize::from(*shared),
            payload,
        )?)
    } else if let SsaOp::MakeEnumVariant { def, class } = op {
        let class_v = heap::boxed_value(b, ctx, values, *class)?;
        Out::Boxed(classops::emit_make_enum_variant(b, ctx, def, class_v)?)
    } else if let SsaOp::LoadGlobalIdx(slot) = op {
        let boxed = globals::emit_load(b, ctx, *slot)?;
        Out::Boxed(boxed)
    } else if let SsaOp::LoadNativeGlobalIdx(slot) = op {
        let boxed = globals::emit_native_load(b, ctx, *slot)?;
        Out::Boxed(boxed)
    } else if let SsaOp::This = op {
        let boxed = props::emit_this(ctx)?;
        Out::Trusted(boxed)
    } else if let SsaOp::Binary {
        op: vn_types::ssa::SsaBinOp::StrConcat,
        lhs,
        rhs,
    } = op
    {
        let join = ctx.helpers.str_concat;
        Out::Boxed(text::emit_join(b, ctx, values, join, *lhs, *rhs)?)
    } else if let SsaOp::Binary {
        op: vn_types::ssa::SsaBinOp::StrAppend,
        lhs,
        rhs,
    } = op
    {
        let join = ctx.helpers.str_append;
        Out::Boxed(text::emit_join(b, ctx, values, join, *lhs, *rhs)?)
    } else if let SsaOp::Unary {
        op: vn_types::ssa::SsaUnOp::StrOwn,
        operand,
    } = op
    {
        Out::Boxed(text::emit_own(b, ctx, values, *operand)?)
    } else if let SsaOp::Binary {
        op: vn_types::ssa::SsaBinOp::StrEq,
        lhs,
        rhs,
    } = op
    {
        let a = heap::boxed_parts(b, ctx, values, *lhs)?;
        let c = heap::boxed_parts(b, ctx, values, *rhs)?;
        let constant = sso_operand(ctx, *lhs, *rhs);
        if let Some(d) = dest
            && ctx.fuse_ok.get()
            && ctx.fusable_cmp.contains(&d)
            && !ctx.try_live.contains(&d)
        {
            *ctx.pending_cmp.borrow_mut() = Some(super::super::generic::PendingStrCmp {
                dest: d,
                is_eq: true,
                helper: ctx.helpers.eq,
                a,
                c,
                constant,
            });
            return Ok(Some(Some(Out::Native(b.ins().iconst(types::I64, 0)))));
        }
        let cond = super::super::generic::str_compare(
            b,
            ctx.cc,
            ctx.helpers.eq,
            ctx.exec_ctx,
            true,
            a,
            c,
            constant.as_ref(),
        );
        Out::Native(cond)
    } else if let SsaOp::Binary {
        op: vn_types::ssa::SsaBinOp::StrNe,
        lhs,
        rhs,
    } = op
    {
        let a = heap::boxed_parts(b, ctx, values, *lhs)?;
        let c = heap::boxed_parts(b, ctx, values, *rhs)?;
        let constant = sso_operand(ctx, *lhs, *rhs);
        if let Some(d) = dest
            && ctx.fuse_ok.get()
            && ctx.fusable_cmp.contains(&d)
            && !ctx.try_live.contains(&d)
        {
            *ctx.pending_cmp.borrow_mut() = Some(super::super::generic::PendingStrCmp {
                dest: d,
                is_eq: false,
                helper: ctx.helpers.neq,
                a,
                c,
                constant,
            });
            return Ok(Some(Some(Out::Native(b.ins().iconst(types::I64, 0)))));
        }
        let cond = super::super::generic::str_compare(
            b,
            ctx.cc,
            ctx.helpers.neq,
            ctx.exec_ctx,
            false,
            a,
            c,
            constant.as_ref(),
        );
        Out::Native(cond)
    } else if let SsaOp::Binary {
        op: op @ (vn_types::ssa::SsaBinOp::BitsEq | vn_types::ssa::SsaBinOp::BitsNe),
        lhs,
        rhs,
    } = op
    {
        use cranelift_codegen::ir::condcodes::IntCC;
        let kind = ctx.mir.value_ty(*lhs);
        let one_word = kind == ctx.mir.value_ty(*rhs)
            && crate::clif::native_abi::NativeClass::of(kind)
                == crate::clif::native_abi::NativeClass::Word;
        let same = if one_word {
            let a = load_value(b, ctx, values, *lhs)?;
            let c = load_value(b, ctx, values, *rhs)?;
            b.ins().icmp(IntCC::Equal, a, c)
        } else {
            let (a_tag, a_payload) = heap::boxed_parts(b, ctx, values, *lhs)?;
            let (c_tag, c_payload) = heap::boxed_parts(b, ctx, values, *rhs)?;
            let tag_eq = b.ins().icmp(IntCC::Equal, a_tag, c_tag);
            let payload_eq = b.ins().icmp(IntCC::Equal, a_payload, c_payload);
            b.ins().band(tag_eq, payload_eq)
        };
        let same = b.ins().uextend(cranelift_codegen::ir::types::I64, same);
        let cond = if *op == vn_types::ssa::SsaBinOp::BitsEq {
            same
        } else {
            b.ins().bxor_imm_u(same, 1)
        };
        Out::Native(cond)
    } else if let SsaOp::BuildStr { parts } = op {
        let boxed = heap::emit_build_str(b, ctx, values, parts)?;
        Out::Boxed(boxed)
    } else if let SsaOp::BuildArray { elements, storage } = op {
        let shape = new_array::Shape::Array(*storage);
        Out::Boxed(new_array::emit(b, ctx, values, elements, shape)?)
    } else if let SsaOp::BuildTuple { elements } = op {
        let shape = new_array::Shape::Tuple;
        Out::Boxed(new_array::emit(b, ctx, values, elements, shape)?)
    } else if let SsaOp::BuildMap { pairs } = op {
        let boxed = heap::emit_build_map(b, ctx, values, pairs)?;
        Out::Boxed(boxed)
    } else if let SsaOp::BuildObject { pairs } = op {
        let boxed = build_object::emit_build_object(b, ctx, values, pairs)?;
        Out::Boxed(boxed)
    } else if let SsaOp::GetIndex { object, index } = op {
        Out::Boxed(props::emit_get_index(b, ctx, values, *object, *index)?)
    } else if let SsaOp::MapGetIndex { object, index } = op {
        Out::Boxed(super::call::emit_map_get(b, ctx, values, *object, *index)?)
    } else if let SsaOp::GetFixedField {
        object,
        slot,
        offset,
        access,
    } = op
    {
        props::emit_get_fixed_field(b, ctx, values, *object, *slot, *offset, *access, dest)?
    } else if let SsaOp::GetProperty { object, name } = op {
        Out::Boxed(props::emit_get_property(
            b,
            ctx,
            values,
            *object,
            props::MemberSite::Named(name),
            inst.cache_slot()?,
        )?)
    } else if let SsaOp::InterfaceGet { object, selector } = op {
        Out::Boxed(props::emit_get_property(
            b,
            ctx,
            values,
            *object,
            props::MemberSite::Selector(*selector),
            inst.cache_slot()?,
        )?)
    } else if let SsaOp::MakeClass { name, super_class } = op {
        let boxed = classops::emit_make_class(b, ctx, values, name, *super_class)?;
        Out::Boxed(boxed)
    } else if let SsaOp::GetSuper { name } = op {
        let boxed = classops::emit_get_super(b, ctx, name)?;
        Out::Boxed(boxed)
    } else if let SsaOp::KindOf { operand } = op {
        let boxed = heap::emit_unary_boxed(b, ctx, values, *operand, ctx.helpers.kind_of_val)?;
        Out::Boxed(boxed)
    } else if let SsaOp::KindTest { operand, kind } = op {
        Out::Native(super::kind_test::emit(b, ctx, values, *operand, *kind)?)
    } else if let SsaOp::InstanceClass { operand } = op {
        Out::Native(classops::emit_instance_class(b, ctx, values, *operand)?)
    } else if let SsaOp::ClassIdentity { operand } = op {
        Out::Native(classops::emit_class_identity(b, ctx, values, *operand)?)
    } else if let SsaOp::ClosureFunction { operand } = op {
        Out::Native(super::closures::emit_closure_function(
            b, ctx, values, *operand,
        )?)
    } else if let SsaOp::TypeTest { value, class } = op {
        Out::Native(super::class_test::emit(b, ctx, values, *value, *class)?)
    } else if let SsaOp::ToString { operand } = op {
        let boxed = heap::emit_unary_boxed(b, ctx, values, *operand, ctx.helpers.to_string)?;
        Out::Boxed(boxed)
    } else if let SsaOp::IsArray { operand } = op {
        Out::Native(heap::emit_is_array(b, ctx, values, *operand)?)
    } else if let SsaOp::GetEnumName { operand } = op {
        let boxed = heap::emit_unary_boxed(b, ctx, values, *operand, ctx.helpers.get_enum_name)?;
        Out::Boxed(boxed)
    } else if let SsaOp::GetEnumTag { operand } = op {
        Out::Native(heap::emit_enum_tag(b, ctx, values, *operand)?)
    } else if let SsaOp::ArrayLength { operand } = op {
        props::emit_array_length(b, ctx, values, *operand)?
    } else if let SsaOp::BytesLength { operand } = op {
        let boxed = props::emit_bytes_length(b, ctx, values, *operand)?;
        Out::Native(unbox_int(b, boxed))
    } else if let SsaOp::StrLength { operand } = op {
        Out::Native(super::text::emit_length(b, ctx, values, *operand)?)
    } else if let SsaOp::IsNull { operand } = op {
        let a = load_value(b, ctx, values, *operand)?;
        let (tag, _) = b.ins().isplit(a);
        let c = b.ins().icmp_imm_u(
            cranelift_codegen::ir::condcodes::IntCC::Equal,
            tag,
            vn_types::vm_value::KIND_NULL as i64,
        );
        Out::Native(b.ins().uextend(cranelift_codegen::ir::types::I64, c))
    } else {
        return Ok(None);
    };
    Ok(Some(Some(v)))
}

fn sso_operand(
    ctx: &Ctx<'_>,
    lhs: ValueId,
    rhs: ValueId,
) -> Option<super::super::generic::SsoConst> {
    let (k, on_rhs) = match (ctx.sso_consts.get(&rhs), ctx.sso_consts.get(&lhs)) {
        (Some(k), _) => (k, true),
        (None, Some(k)) => (k, false),
        (None, None) => return None,
    };
    Some(super::super::generic::SsoConst {
        tag: k.tag,
        payload: k.payload,
        on_rhs,
    })
}
