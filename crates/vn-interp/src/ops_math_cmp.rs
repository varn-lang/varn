pub(crate) mod arith_float;
pub(crate) mod arith_generic;
pub(crate) mod arith_imm;
pub(crate) mod arith_int;
pub(crate) mod cmp_float;
pub(crate) mod cmp_generic_str;
pub(crate) mod cmp_int;

use crate::ops_math_cmp::arith_float::exec_float_arith;
use crate::ops_math_cmp::arith_generic::exec_generic_binary;
use crate::ops_math_cmp::arith_generic::exec_unary;
use crate::ops_math_cmp::arith_imm::exec_imm;
use crate::ops_math_cmp::arith_int::exec_int_arith;
use crate::ops_math_cmp::cmp_float::exec_float_cmp;
use crate::ops_math_cmp::cmp_generic_str::exec_generic_cmp;
use crate::ops_math_cmp::cmp_generic_str::exec_str_op;
use crate::ops_math_cmp::cmp_int::exec_int_cmp;
use vn_core::OpCode;
use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

#[cold]
#[inline(never)]
fn int_overflow(op: &str, a: i64, b: i64) -> vn_vm::error::RuntimeError {
    vn_vm::error::RuntimeError::integer_overflow(format!(
        "integer overflow: {a} {op} {b} is outside int ({}..={})",
        vn_core::INT_MIN,
        vn_core::INT_MAX
    ))
}

#[inline(always)]
pub(crate) fn exec_math_cmp_op(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    _frame_idx: usize,
    _closure: &VmClosure,
    first_reg: usize,
) -> VmResult<bool> {
    match op {
        OpCode::Add
        | OpCode::Sub
        | OpCode::Mul
        | OpCode::Div
        | OpCode::Mod
        | OpCode::Pow
        | OpCode::BitAnd
        | OpCode::BitOr
        | OpCode::BitXor
        | OpCode::Shl
        | OpCode::Shr
        | OpCode::Ushr => {
            exec_generic_binary(cx, op, code, ip, base, first_reg)?;
        }

        OpCode::Negate | OpCode::Not => {
            exec_unary(cx, op, code, ip, base, first_reg)?;
        }

        OpCode::AddImm
        | OpCode::SubImm
        | OpCode::LtImm
        | OpCode::LteImm
        | OpCode::GtImm
        | OpCode::GteImm
        | OpCode::EqImm
        | OpCode::NeqImm => {
            exec_imm(cx, op, code, ip, base, first_reg)?;
        }

        OpCode::AddInt
        | OpCode::SubInt
        | OpCode::MulInt
        | OpCode::DivInt
        | OpCode::ModInt
        | OpCode::PowInt => {
            exec_int_arith(cx, op, code, ip, base, first_reg)?;
        }

        OpCode::LtInt
        | OpCode::GtInt
        | OpCode::LteInt
        | OpCode::GteInt
        | OpCode::EqInt
        | OpCode::NeqInt => {
            exec_int_cmp(cx, op, code, ip, base, first_reg)?;
        }

        OpCode::AddFloat
        | OpCode::SubFloat
        | OpCode::MulFloat
        | OpCode::DivFloat
        | OpCode::ModFloat
        | OpCode::PowFloat => {
            exec_float_arith(cx, op, code, ip, base, first_reg)?;
        }

        OpCode::LtFloat
        | OpCode::GtFloat
        | OpCode::LteFloat
        | OpCode::GteFloat
        | OpCode::EqFloat
        | OpCode::NeqFloat => {
            exec_float_cmp(cx, op, code, ip, base, first_reg)?;
        }

        OpCode::Eq
        | OpCode::Neq
        | OpCode::EqStr
        | OpCode::EqBool
        | OpCode::EqChar
        | OpCode::NeqStr
        | OpCode::NeqBool
        | OpCode::NeqChar
        | OpCode::Lt
        | OpCode::Lte
        | OpCode::Gt
        | OpCode::Gte => {
            exec_generic_cmp(cx, op, code, ip, base, first_reg)?;
        }
        OpCode::ToString
        | OpCode::StrOwn
        | OpCode::StrConcat
        | OpCode::StrAppend
        | OpCode::BuildStr
        | OpCode::StrLength
        | OpCode::StrSlice => {
            exec_str_op(cx, op, code, ip, base, first_reg)?;
        }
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
        | OpCode::LoadIntZero
        | OpCode::LoadIntOne
        | OpCode::LoadIntMinusOne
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
        | OpCode::BinU64
        | OpCode::BytesLength => return Ok(false),
    }

    Ok(true)
}
