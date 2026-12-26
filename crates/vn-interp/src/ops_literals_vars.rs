use vn_core::OpCode;
use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

use super::{hi, lo};
use crate::reg_ops::exec_variable_op;

#[inline(always)]
pub(crate) fn exec_literals_vars_op(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<bool> {
    match op {
        OpCode::LoadNull => {
            cx.stack
                .unbox_into_reg(base, first_reg, vn_vm::value::VmValue::null())?;
        }
        OpCode::LoadTrue => {
            cx.stack
                .unbox_into_reg(base, first_reg, vn_vm::value::VmValue::bool_true())?;
        }
        OpCode::LoadFalse => {
            cx.stack
                .unbox_into_reg(base, first_reg, vn_vm::value::VmValue::bool_false())?;
        }
        OpCode::LoadInt => {
            let val = vn_vm::exec::fetch::peek_word(code, *ip) as i16;
            *ip += 1;
            cx.stack.unbox_into_reg(
                base,
                first_reg,
                vn_vm::value::VmValue::from_int(val as i64),
            )?;
        }
        OpCode::LoadIntZero => {
            cx.stack
                .unbox_into_reg(base, first_reg, vn_vm::value::VmValue::from_int(0))?;
        }
        OpCode::LoadIntOne => {
            cx.stack
                .unbox_into_reg(base, first_reg, vn_vm::value::VmValue::from_int(1))?;
        }
        OpCode::LoadIntMinusOne => {
            cx.stack
                .unbox_into_reg(base, first_reg, vn_vm::value::VmValue::from_int(-1))?;
        }
        OpCode::LoadConst => {
            let cidx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            let nv = closure.constants[cidx];
            cx.stack.unbox_into_reg(base, first_reg, nv)?;
        }
        OpCode::Move => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;

            cx.stack.mov(base, first_reg, hi(w1))?;
        }
        OpCode::LoadGlobalIdx => {
            let nv = closure
                .globals
                .read(vn_vm::exec::fetch::peek_word(code, *ip).into());
            *ip += 1;
            cx.stack.unbox_into_reg(base, first_reg, nv)?;
        }
        OpCode::LoadNativeGlobalIdx => {
            let gidx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            debug_assert!(
                gidx < cx.globals_ref().values.len(),
                "LoadNativeGlobalIdx out of bounds: {gidx} >= {}",
                cx.globals_ref().values.len()
            );
            let nv = cx.globals_ref().values[gidx];
            cx.stack.unbox_into_reg(base, first_reg, nv)?;
            cx.record_hotspot_global(gidx);
        }
        OpCode::StoreGlobalIdx | OpCode::DefineGlobalIdx => {
            let src = (vn_vm::exec::fetch::peek_word(code, *ip) >> 8) as usize;
            let slot = vn_vm::exec::fetch::peek_word_at(code, *ip, 1);
            *ip += 2;
            closure
                .globals
                .write(slot.into(), cx.stack.box_reg(base, src));
        }
        OpCode::LoadGlobal | OpCode::StoreGlobal | OpCode::DefineGlobal => {
            cx.frames[frame_idx].ip = *ip;
            exec_variable_op(cx, op, code, ip, base, frame_idx, closure, first_reg)?;
        }
        OpCode::LoadUpvalue => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let (dest, uv) = (hi(w1), lo(w1));
            let nv = closure.upvalues[uv].read(&cx.stack);
            cx.stack.unbox_into_reg(base, dest, nv)?;
        }
        OpCode::StoreUpvalue => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let (uv, src) = (hi(w1), lo(w1));
            let val = cx.stack.box_reg(base, src);
            closure.upvalues[uv].write(val, &mut cx.stack, &mut cx.heap)?;
        }
        OpCode::LoadUpvalueOf => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let of = cx.stack.box_reg(base, hi(w1));
            let value = vn_vm::exec::closures::read_upvalue_of(cx, of, lo(w1))?;
            cx.stack.unbox_into_reg(base, first_reg, value)?;
        }
        OpCode::StoreUpvalueOf => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let of = cx.stack.box_reg(base, first_reg);
            let value = cx.stack.box_reg(base, lo(w1));
            vn_vm::exec::closures::write_upvalue_of(cx, of, hi(w1), value)?;
        }
        OpCode::CloseUpvalue => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let lowest = hi(w1);
            cx.close_upvalues_from_reg(base, lowest);
        }
        OpCode::Add
        | OpCode::Sub
        | OpCode::Mul
        | OpCode::Div
        | OpCode::Mod
        | OpCode::Pow
        | OpCode::Negate
        | OpCode::Not
        | OpCode::ToString
        | OpCode::StrOwn
        | OpCode::Eq
        | OpCode::Neq
        | OpCode::Lt
        | OpCode::Lte
        | OpCode::Gt
        | OpCode::Gte
        | OpCode::BitAnd
        | OpCode::BitOr
        | OpCode::BitXor
        | OpCode::Shl
        | OpCode::Shr
        | OpCode::Ushr
        | OpCode::Jump
        | OpCode::JumpIfFalse
        | OpCode::JumpIfTrue
        | OpCode::Loop
        | OpCode::Call
        | OpCode::CallMethod
        | OpCode::InvokeVirtual
        | OpCode::InvokeSlot
        | OpCode::IfaceGet
        | OpCode::IfaceSet
        | OpCode::IfaceInvoke
        | OpCode::SuperInvokeSlot
        | OpCode::CallSpread
        | OpCode::Return
        | OpCode::BuildArray
        | OpCode::BuildTuple
        | OpCode::BuildObject
        | OpCode::BuildObjectWithShape
        | OpCode::GetIndex
        | OpCode::SetIndex
        | OpCode::ObjectRest
        | OpCode::ObjectMerge
        | OpCode::GetProperty
        | OpCode::GetSlotMethod
        | OpCode::GetPropertyMaybe
        | OpCode::SetProperty
        | OpCode::GetFixedField
        | OpCode::SetFixedField
        | OpCode::GetSuper
        | OpCode::GetSuperSlot
        | OpCode::MakeClosure
        | OpCode::MakeClass
        | OpCode::Inherit
        | OpCode::Method
        | OpCode::DefineStatic
        | OpCode::DefineGetter
        | OpCode::DefineSetter
        | OpCode::DefineStaticGetter
        | OpCode::DefineStaticSetter
        | OpCode::DeclareLayout
        | OpCode::FreezeClass
        | OpCode::AllocInstance
        | OpCode::BindMethod
        | OpCode::KindOf
        | OpCode::TypeTest
        | OpCode::In
        | OpCode::IsNull
        | OpCode::IsArray
        | OpCode::AssertNotNull
        | OpCode::StrConcat
        | OpCode::StrAppend
        | OpCode::StrLength
        | OpCode::StrSlice
        | OpCode::ArrayLength
        | OpCode::ArrayPush
        | OpCode::ArrayPop
        | OpCode::ArrayExtend
        | OpCode::WrapSpread
        | OpCode::MakeEnumVariant
        | OpCode::NewVariant
        | OpCode::GetEnumTag
        | OpCode::InstanceClass
        | OpCode::ClassIdentity
        | OpCode::ClosureFunction
        | OpCode::GetEnumName
        | OpCode::CallNativeOpSpread
        | OpCode::Await
        | OpCode::Spawn
        | OpCode::GenFrame
        | OpCode::GenLoad
        | OpCode::GenStore
        | OpCode::GenSave
        | OpCode::GenRestore
        | OpCode::Try
        | OpCode::Throw
        | OpCode::PopTry
        | OpCode::LoadModule
        | OpCode::LoadModuleSlot
        | OpCode::StoreModuleSlot
        | OpCode::InvokeRuntimeStatic
        | OpCode::AddImm
        | OpCode::SubImm
        | OpCode::LtImm
        | OpCode::LteImm
        | OpCode::GtImm
        | OpCode::GteImm
        | OpCode::EqImm
        | OpCode::NeqImm
        | OpCode::BuildStr
        | OpCode::BinU64
        | OpCode::AddInt
        | OpCode::SubInt
        | OpCode::MulInt
        | OpCode::DivInt
        | OpCode::LtInt
        | OpCode::GtInt
        | OpCode::LteInt
        | OpCode::GteInt
        | OpCode::EqInt
        | OpCode::NeqInt
        | OpCode::AddFloat
        | OpCode::SubFloat
        | OpCode::MulFloat
        | OpCode::DivFloat
        | OpCode::ModFloat
        | OpCode::PowFloat
        | OpCode::LtFloat
        | OpCode::GtFloat
        | OpCode::LteFloat
        | OpCode::GteFloat
        | OpCode::EqFloat
        | OpCode::NeqFloat
        | OpCode::EqStr
        | OpCode::EqBool
        | OpCode::EqChar
        | OpCode::NeqStr
        | OpCode::NeqBool
        | OpCode::NeqChar
        | OpCode::ModInt
        | OpCode::PowInt
        | OpCode::Intrinsic
        | OpCode::LoadStaticFn
        | OpCode::CallSelf
        | OpCode::Nop
        | OpCode::ArrayGetIndex
        | OpCode::BytesGetIndex
        | OpCode::ArraySetIndex
        | OpCode::BytesSetIndex
        | OpCode::CallNativeOp
        | OpCode::IntrinsicDirect
        | OpCode::BuildMap
        | OpCode::MapGetIndex
        | OpCode::MapSetIndex
        | OpCode::Convert
        | OpCode::BytesLength => return Ok(false),
    }

    Ok(true)
}
