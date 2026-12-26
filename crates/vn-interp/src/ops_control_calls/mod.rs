use vn_core::OpCode;
use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

pub(crate) mod calls;
pub(crate) mod jumps;

pub(super) enum ControlCallFlow {
    ContinueInstruction,
    ContinueFrame,
    Return(vn_vm::value::VmValue),
}

#[inline(always)]
pub(crate) fn exec_control_calls_op(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
    depth: usize,
) -> VmResult<Option<ControlCallFlow>> {
    match op {
        OpCode::Jump => Ok(Some(jumps::exec_jump(code, ip)?)),
        OpCode::Loop => Ok(Some(jumps::exec_loop(cx, code, ip, frame_idx, closure)?)),
        OpCode::JumpIfFalse => Ok(Some(jumps::exec_jump_if_false(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::JumpIfTrue => Ok(Some(jumps::exec_jump_if_true(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::Return => Ok(Some(jumps::exec_return(cx, code, ip, base, depth)?)),
        OpCode::Call => Ok(Some(calls::exec_call(cx, code, ip, base, frame_idx)?)),
        OpCode::CallSelf => Ok(Some(calls::exec_call_self(cx, code, ip, base, frame_idx)?)),
        OpCode::CallMethod => Ok(Some(calls::exec_call_method(
            cx, code, ip, base, frame_idx, closure, first_reg,
        )?)),
        OpCode::InvokeVirtual => Ok(Some(calls::exec_invoke_virtual(
            cx, code, ip, base, frame_idx, closure, first_reg,
        )?)),
        OpCode::InvokeSlot => Ok(Some(calls::exec_invoke_slot(
            cx, code, ip, base, frame_idx, closure, first_reg,
        )?)),
        OpCode::IfaceInvoke => Ok(Some(calls::exec_interface_invoke(
            cx, code, ip, base, frame_idx, closure, first_reg,
        )?)),
        OpCode::SuperInvokeSlot => Ok(Some(calls::exec_super_invoke_slot(
            cx, code, ip, base, frame_idx,
        )?)),
        OpCode::CallSpread => Ok(Some(calls::exec_call_spread(
            cx, code, ip, base, frame_idx,
        )?)),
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
        | OpCode::IfaceGet
        | OpCode::IfaceSet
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
        | OpCode::BytesLength => Ok(None),
    }
}
