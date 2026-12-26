use vn_core::OpCode;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::value::VmValue;

use super::super::{hi, lo};
mod strings;
pub(crate) use strings::*;

pub(crate) fn exec_generic_cmp(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<()> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let a = cx.stack.box_reg(base, hi(w1));
    let b = cx.stack.box_reg(base, lo(w1));
    let r = match op {
        OpCode::Eq | OpCode::EqStr => VmValue::from_bool(vn_vm::exec::compare::eq(a, b, &cx.heap)),
        OpCode::EqBool | OpCode::EqChar => VmValue::from_bool(a.bits_eq(b)),
        OpCode::NeqBool | OpCode::NeqChar => VmValue::from_bool(!a.bits_eq(b)),
        OpCode::Neq | OpCode::NeqStr => {
            VmValue::from_bool(vn_vm::exec::compare::neq(a, b, &cx.heap))
        }
        OpCode::Lt => VmValue::from_bool(vn_vm::exec::compare::lt_heap(a, b, &cx.heap)),
        OpCode::Lte => VmValue::from_bool(vn_vm::exec::compare::lte_heap(a, b, &cx.heap)),
        OpCode::Gt => VmValue::from_bool(vn_vm::exec::compare::gt_heap(a, b, &cx.heap)),
        OpCode::Gte => VmValue::from_bool(vn_vm::exec::compare::gte_heap(a, b, &cx.heap)),
        OpCode::LoadConst
        | OpCode::LoadNull
        | OpCode::LoadTrue
        | OpCode::LoadFalse
        | OpCode::LoadInt
        | OpCode::Move
        | OpCode::LoadGlobal
        | OpCode::StoreGlobal
        | OpCode::DefineGlobal
        | OpCode::DefineGlobalIdx
        | OpCode::LoadGlobalIdx
        | OpCode::StoreGlobalIdx
        | OpCode::LoadUpvalue
        | OpCode::LoadUpvalueOf
        | OpCode::StoreUpvalue
        | OpCode::StoreUpvalueOf
        | OpCode::CloseUpvalue
        | OpCode::Add
        | OpCode::Sub
        | OpCode::Mul
        | OpCode::Div
        | OpCode::Mod
        | OpCode::Pow
        | OpCode::Negate
        | OpCode::Not
        | OpCode::ToString
        | OpCode::StrOwn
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
        | OpCode::LoadIntZero
        | OpCode::LoadIntOne
        | OpCode::LoadIntMinusOne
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
        | OpCode::LoadNativeGlobalIdx
        | OpCode::BuildMap
        | OpCode::MapGetIndex
        | OpCode::MapSetIndex
        | OpCode::Convert
        | OpCode::BytesLength => {
            return Err(vn_vm::error::RuntimeError::new(
                "mismatched opcode dispatcher: BytesLength",
            ));
        }
    };
    cx.stack.unbox_into_reg(base, first_reg, r)?;
    Ok(())
}
