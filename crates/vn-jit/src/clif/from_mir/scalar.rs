use super::scalar_ops::{emit_bin, emit_un};
use cranelift_codegen::ir::{types, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use vn_types::mir::MirOp;
use vn_types::register_meta::SlotKind;
use vn_types::ssa::{SsaBinOp, SsaOp, SsaUnOp};

use super::{
    call, closures, dynop, element, exceptions, globals, heap, heapvalue, is_heap, load_value,
    numeric, Ctx, Out,
};

pub(super) fn emit_inst(
    b: &mut FunctionBuilder,
    ctx: &Ctx<'_>,
    values: &mut [Option<Value>],
    inst: &vn_types::mir::MirInst,
) -> Result<Option<Out>, String> {
    let dest = inst.dest;
    let op = match &inst.op {
        MirOp::Source(op) => op,
        MirOp::Forward { .. } => return Ok(None),
        MirOp::RefreshView { view, array } => {
            element::emit_view(b, ctx, values, *view, *array)?;
            return Ok(None);
        }
        MirOp::ArrayView { array, .. } => {
            let view = dest.ok_or("from_mir: view without value")?;
            element::emit_view(b, ctx, values, view, *array)?;
            return Ok(None);
        }
        MirOp::Covers { guards } => {
            return Ok(Some(Out::Native(element::emit_covers(b, ctx, guards)?)));
        }
        MirOp::ElementLoad {
            view,
            array,
            index,
            checked,
        } => {
            let access = element::Access {
                checked: *checked,
                view: *view,
                array: *array,
                index: *index,
            };
            return Ok(Some(element::emit_load(b, ctx, values, access, dest)?));
        }
        MirOp::ElementStore {
            view,
            array,
            index,
            value,
            checked,
        } => {
            let access = element::Access {
                checked: *checked,
                view: *view,
                array: *array,
                index: *index,
            };
            element::emit_store(b, ctx, values, access, *value)?;
            return Ok(None);
        }
    };
    if let Some(out) = heapvalue::emit(b, ctx, values, inst)? {
        return Ok(out);
    }
    if let Some(out) = super::extra::try_emit(b, ctx, values, inst)? {
        return Ok(out);
    }

    let dest_ty = dest.map(|d| ctx.mir.value_ty(d));
    let v = match op {
        SsaOp::ConstInt(n) => b.ins().iconst(types::I64, *n),
        SsaOp::ConstU64(n) => b.ins().iconst(types::I64, *n as i64),
        SsaOp::ConstF32(f) => b.ins().f64const(f64::from(*f)),
        SsaOp::ConstFloat(f) => b.ins().f64const(*f),
        SsaOp::ConstBool(x) => b.ins().iconst(types::I64, i64::from(*x)),
        SsaOp::Convert { operand, conv } => {
            return Ok(Some(numeric::emit_convert(
                b, ctx, values, *operand, *conv,
            )?))
        }
        SsaOp::ArraySetIndex {
            object,
            index,
            value,
        } if ctx.mir.value_ty(*index) == vn_types::register_meta::SlotKind::Int => {
            let key = load_value(b, ctx, values, *index)?;
            element::emit_tagged_store(b, ctx, values, *object, key, *value)?;
            return Ok(None);
        }
        SsaOp::ArraySetIndex {
            object,
            index,
            value,
        }
        | SsaOp::BytesSetIndex {
            object,
            index,
            value,
        } => {
            let key = load_value(b, ctx, values, *index)?;
            element::store_through_helper(b, ctx, values, *object, key, *value)?;
            return Ok(None);
        }
        SsaOp::ArrayGetIndex { .. } | SsaOp::BytesGetIndex { .. } => {
            return Err("from_mir: element load left undecomposed".into())
        }
        SsaOp::IntrinsicCall { object, args, wire } => {
            return Ok(Some(numeric::emit_intrinsic(
                b, ctx, values, *object, args, *wire, dest,
            )?))
        }

        SsaOp::Cast { operand } => {
            let from = ctx.mir.value_ty(*operand);
            let to = dest_ty.ok_or("from_mir: cast without dest")?;
            let a = load_value(b, ctx, values, *operand)?;
            return Ok(Some(match (from, to) {
                (SlotKind::Int, SlotKind::Float | SlotKind::F32) => {
                    Out::Native(b.ins().fcvt_from_sint(types::F64, a))
                }
                (SlotKind::Int, SlotKind::Int)
                | (SlotKind::U64, SlotKind::U64)
                | (SlotKind::Float, SlotKind::Float)
                | (SlotKind::F32, SlotKind::F32)
                | (SlotKind::F32, SlotKind::Float)
                | (SlotKind::Bool, SlotKind::Bool)
                | (SlotKind::Char, SlotKind::Char)
                | (SlotKind::Variant, SlotKind::Variant)
                | (SlotKind::Bool, SlotKind::Int)
                | (SlotKind::Int, SlotKind::Bool) => Out::Native(a),
                (
                    SlotKind::Int
                    | SlotKind::U64
                    | SlotKind::Float
                    | SlotKind::F32
                    | SlotKind::Bool
                    | SlotKind::Char
                    | SlotKind::Variant,
                    to,
                ) if is_heap(to) => Out::Boxed(heap::boxed_value(b, ctx, values, *operand)?),
                (from, to) if is_heap(from) && from == to => Out::Native(a),
                (from, _) if is_heap(from) => Out::Boxed(a),
                (from, to) => return Err(format!("from_mir: cast {from:?} -> {to:?}")),
            }));
        }

        SsaOp::Binary {
            op: SsaBinOp::Dyn(op),
            lhs,
            rhs,
        } => {
            return Ok(Some(dynop::emit_bin(
                b, ctx, values, *op, *lhs, *rhs, dest_ty,
            )?))
        }
        SsaOp::Unary {
            op: SsaUnOp::Dyn(op),
            operand,
        } => {
            return Ok(Some(dynop::emit_un(
                b, ctx, values, *op, *operand, dest_ty,
            )?))
        }
        SsaOp::Binary {
            op: SsaBinOp::U64(op),
            lhs,
            rhs,
        } => {
            return Ok(Some(super::u64_ops::emit(
                b, ctx, values, *op, *lhs, *rhs, dest_ty,
            )?))
        }
        SsaOp::Binary { op, lhs, rhs } => {
            let a = load_value(b, ctx, values, *lhs)?;
            let c = load_value(b, ctx, values, *rhs)?;
            let in_range = dest.is_some_and(|d| ctx.in_range_steps.contains(&d));
            let no_overflow = dest.is_some_and(|d| ctx.no_overflow.contains(&d));
            let exact = emit_bin(b, ctx, *op, a, c, in_range, no_overflow)?;
            rounded_to(b, exact, dest_ty)
        }
        SsaOp::Unary { op, operand } => {
            let a = load_value(b, ctx, values, *operand)?;
            emit_un(b, ctx, *op, a)?
        }
        SsaOp::SelfCall { args } => {
            if ctx.frame.is_some() {
                return Ok(Some(Out::Boxed(call::emit_self_call_framed(
                    b, ctx, values, args,
                )?)));
            }
            let abi = ctx
                .self_abi
                .as_ref()
                .ok_or("from_mir: frameless self-call without a self-call ABI")?;
            let next_depth = if ctx.redundant_self_guards.contains(&ctx.site_ip.get()) {
                b.ins().iadd_imm_u(abi.depth, 1)
            } else {
                super::stack_exit::guard_self_call(b, ctx, abi)
            };
            let mut a = vec![ctx.exec_ctx, next_depth];
            for v in args {
                a.push(load_value(b, ctx, values, *v)?);
            }
            let call = b.ins().call(ctx.self_ref, &a);
            let returned = b.inst_results(call)[0];
            super::stack_exit::stop_if_self_call_failed(b, ctx, abi);
            returned
        }
        SsaOp::MethodCall { recv, name, args } => {
            return Ok(Some(Out::Boxed(call::emit_method_call(
                b,
                ctx,
                values,
                *recv,
                name,
                args,
                inst.cache_slot()?,
                dest,
            )?)))
        }
        SsaOp::InvokeSlot { recv, slot, args } => {
            return Ok(Some(call::emit_invoke_slot(
                b,
                ctx,
                values,
                *recv,
                call::InvokeTarget::Slot(*slot),
                args,
                inst.cache_slot()?,
                dest,
            )?))
        }
        SsaOp::InterfaceInvoke {
            recv,
            selector,
            args,
        } => {
            return Ok(Some(call::emit_invoke_slot(
                b,
                ctx,
                values,
                *recv,
                call::InvokeTarget::Selector(*selector),
                args,
                inst.cache_slot()?,
                dest,
            )?))
        }
        SsaOp::CallNativeOp {
            object,
            args,
            op_id,
        } => {
            return Ok(Some(Out::Boxed(call::emit_call_native_op(
                b, ctx, values, *object, args, *op_id,
            )?)))
        }
        SsaOp::Call { callee, args, .. } => {
            return Ok(Some(call::emit_call(b, ctx, values, *callee, args, dest)?))
        }
        SsaOp::CallDirect { callee, args, .. } => {
            let site = inst.cache_slot()?;
            return Ok(Some(call::emit_direct(
                b,
                ctx,
                values,
                call::DirectCall {
                    callee: *callee,
                    args,
                    dest,
                    site,
                },
            )?));
        }
        SsaOp::AllocInstance {
            class,
            payload_size,
        } => {
            return Ok(Some(Out::Boxed(
                super::alloc_instance::emit_alloc_instance(b, ctx, values, *class, *payload_size)?,
            )))
        }

        SsaOp::MakeClosure { upvalues, .. } => {
            let proto = ctx
                .mir
                .closure_proto_at(inst.ip)
                .ok_or("from_mir: closure without proto")?;
            return Ok(Some(Out::Boxed(closures::emit_make_closure(
                b, ctx, proto, upvalues,
            )?)));
        }
        SsaOp::LoadCaptured { var } => {
            return Ok(Some(Out::Boxed(closures::emit_load_captured(
                b, ctx, *var,
            )?)))
        }
        SsaOp::StoreCaptured { var, value } => {
            closures::emit_store_captured(b, ctx, values, *var, *value)?;
            return Ok(None);
        }
        SsaOp::LoadUpvalue { closure, index } => {
            return Ok(Some(Out::Boxed(closures::emit_load_upvalue(
                b, ctx, values, *closure, *index,
            )?)))
        }
        SsaOp::StoreUpvalue {
            closure,
            index,
            value,
        } => {
            closures::emit_store_upvalue(b, ctx, values, *closure, *index, *value)?;
            return Ok(None);
        }
        SsaOp::Try { .. } => {
            let landing = inst.resume_point()?;
            exceptions::emit_try(b, ctx, values, landing.ip, &landing.live)?;
            return Ok(None);
        }
        SsaOp::PopTry => {
            exceptions::emit_pop_try(b, ctx)?;
            return Ok(None);
        }

        SsaOp::CatchParam => return Ok(None),
        SsaOp::StoreGlobalIdx { slot, value } => {
            let boxed = heap::boxed_value(b, ctx, values, *value)?;
            globals::emit_store(b, ctx, *slot, boxed)?;
            return Ok(None);
        }
        SsaOp::CloseUpvalues { vars } => {
            closures::emit_close_upvalues(b, ctx, vars)?;
            return Ok(None);
        }

        SsaOp::ConstNull
        | SsaOp::ConstStr(_)
        | SsaOp::ConstChar(_)
        | SsaOp::ConstBigInt(_)
        | SsaOp::ConstDecimal(_)
        | SsaOp::ConstType(_)
        | SsaOp::MakeEnumVariant { .. }
        | SsaOp::NewVariant { .. }
        | SsaOp::LoadGlobalIdx(_)
        | SsaOp::LoadNativeGlobalIdx(_)
        | SsaOp::This
        | SsaOp::IsNull { .. }
        | SsaOp::IsArray { .. }
        | SsaOp::GetEnumTag { .. }
        | SsaOp::InstanceClass { .. }
        | SsaOp::ClassIdentity { .. }
        | SsaOp::ClosureFunction { .. }
        | SsaOp::GetEnumName { .. }
        | SsaOp::KindOf { .. }
        | SsaOp::TypeTest { .. }
        | SsaOp::ToString { .. }
        | SsaOp::BuildStr { .. }
        | SsaOp::BuildArray { .. }
        | SsaOp::BuildMap { .. }
        | SsaOp::BuildObject { .. }
        | SsaOp::GetIndex { .. }
        | SsaOp::MapGetIndex { .. }
        | SsaOp::GetProperty { .. }
        | SsaOp::GetSlotMethod { .. }
        | SsaOp::BindReceiver { .. }
        | SsaOp::SetProperty { .. }
        | SsaOp::ArrayLength { .. }
        | SsaOp::BytesLength { .. }
        | SsaOp::StrLength { .. }
        | SsaOp::GetFixedField { .. }
        | SsaOp::SetIndex { .. }
        | SsaOp::MapSetIndex { .. }
        | SsaOp::ArrayPush { .. }
        | SsaOp::SetFixedField { .. }
        | SsaOp::MakeClass { .. }
        | SsaOp::DeclareLayout { .. }
        | SsaOp::FreezeClass { .. }
        | SsaOp::DefineMember { .. }
        | SsaOp::GetSuper { .. }
        | SsaOp::GetSuperSlot { .. }
        | SsaOp::LoadGlobal(_)
        | SsaOp::StoreGlobal { .. }
        | SsaOp::BuildTuple { .. }
        | SsaOp::BuildArraySpread { .. }
        | SsaOp::BuildObjectSpread { .. }
        | SsaOp::ObjectMerge { .. }
        | SsaOp::ObjectRest { .. }
        | SsaOp::GetPropertyMaybe { .. }
        | SsaOp::AssertNotNull { .. }
        | SsaOp::Range { .. }
        | SsaOp::SuperCall { .. }
        | SsaOp::SuperMethodCall { .. }
        | SsaOp::SuperInvokeSlot { .. }
        | SsaOp::InterfaceGet { .. }
        | SsaOp::InterfaceSet { .. }
        | SsaOp::ExtensionCall { .. }
        | SsaOp::CallSpread { .. }
        | SsaOp::CallNativeSpread { .. }
        | SsaOp::LoadModule { .. }
        | SsaOp::ModuleSlot { .. }
        | SsaOp::StoreModuleSlot { .. }
        | SsaOp::Await { .. }
        | SsaOp::Spawn { .. }
        | SsaOp::Yield { .. }
        | SsaOp::GenFrame
        | SsaOp::GenLoad { .. }
        | SsaOp::GenStore { .. }
        | SsaOp::GenSave
        | SsaOp::GenRestore => return Err("from_mir: heap/extra ops are emitted above".into()),
    };
    Ok(Some(Out::Native(v)))
}

fn rounded_to(b: &mut FunctionBuilder, exact: Value, held: Option<SlotKind>) -> Value {
    if held != Some(SlotKind::F32) {
        return exact;
    }
    let nearest = b.ins().fdemote(types::F32, exact);
    b.ins().fpromote(types::F64, nearest)
}
