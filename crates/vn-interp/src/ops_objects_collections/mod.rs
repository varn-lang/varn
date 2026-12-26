use vn_core::OpCode;
use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

pub(crate) mod closures;
pub(crate) mod indexing;
pub(crate) mod lifecycle;
pub(crate) mod props;

pub(super) enum ObjectFlow {
    ContinueInstruction,
    ContinueFrame,
}

#[inline(always)]
pub(crate) fn exec_objects_collections_op(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<Option<ObjectFlow>> {
    match op {
        OpCode::MakeClosure => Ok(Some(closures::exec_make_closure(
            cx, code, ip, base, closure,
        )?)),
        OpCode::GetProperty => Ok(Some(props::exec_get_property(
            cx, code, ip, base, frame_idx, closure, first_reg,
        )?)),
        OpCode::GetSlotMethod => Ok(Some(props::exec_get_slot_method(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::GetPropertyMaybe => Ok(Some(props::exec_get_property_maybe(
            cx, code, ip, base, closure, first_reg,
        )?)),
        OpCode::SetProperty => Ok(Some(props::exec_set_property(
            cx, code, ip, base, frame_idx, closure, first_reg,
        )?)),
        OpCode::GetFixedField => Ok(Some(props::exec_get_fixed_field(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::SetFixedField => Ok(Some(props::exec_set_fixed_field(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::IfaceGet => Ok(Some(props::exec_interface_get(
            cx, code, ip, base, frame_idx, closure, first_reg,
        )?)),
        OpCode::IfaceSet => Ok(Some(props::exec_interface_set(
            cx, code, ip, base, frame_idx, closure, first_reg,
        )?)),
        OpCode::GetSuper => Ok(Some(props::exec_get_super(
            cx, code, ip, base, frame_idx, closure, first_reg,
        )?)),
        OpCode::GetSuperSlot => Ok(Some(props::exec_get_super_slot(
            cx, code, ip, base, frame_idx, closure, first_reg,
        )?)),
        OpCode::AssertNotNull => Ok(Some(lifecycle::exec_assert_not_null(cx, code, ip, base)?)),
        OpCode::AllocInstance => Ok(Some(lifecycle::exec_alloc_instance(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::DeclareLayout => Ok(Some(lifecycle::exec_declare_layout(
            cx, code, ip, base, closure,
        )?)),
        OpCode::FreezeClass => Ok(Some(lifecycle::exec_freeze_class(cx, code, ip, base)?)),
        OpCode::GetIndex => Ok(Some(indexing::exec_get_index(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::ArrayGetIndex => Ok(Some(indexing::exec_array_get_index(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::BytesGetIndex => Ok(Some(indexing::exec_bytes_get_index(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::MapGetIndex => Ok(Some(indexing::exec_map_get_index(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::SetIndex => Ok(Some(indexing::exec_set_index(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::ArraySetIndex => Ok(Some(indexing::exec_array_set_index(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::BytesSetIndex => Ok(Some(indexing::exec_bytes_set_index(
            cx, code, ip, base, first_reg,
        )?)),
        OpCode::MapSetIndex => Ok(Some(indexing::exec_map_set_index(
            cx, code, ip, base, first_reg,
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
        | OpCode::Jump
        | OpCode::JumpIfFalse
        | OpCode::JumpIfTrue
        | OpCode::Loop
        | OpCode::Call
        | OpCode::CallMethod
        | OpCode::InvokeVirtual
        | OpCode::InvokeSlot
        | OpCode::IfaceInvoke
        | OpCode::SuperInvokeSlot
        | OpCode::CallSpread
        | OpCode::Return
        | OpCode::BuildArray
        | OpCode::BuildTuple
        | OpCode::BuildObject
        | OpCode::BuildObjectWithShape
        | OpCode::ObjectRest
        | OpCode::ObjectMerge
        | OpCode::MakeClass
        | OpCode::Inherit
        | OpCode::Method
        | OpCode::DefineStatic
        | OpCode::DefineGetter
        | OpCode::DefineSetter
        | OpCode::DefineStaticGetter
        | OpCode::DefineStaticSetter
        | OpCode::BindMethod
        | OpCode::KindOf
        | OpCode::TypeTest
        | OpCode::In
        | OpCode::IsNull
        | OpCode::IsArray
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
        | OpCode::CallSelf
        | OpCode::Nop
        | OpCode::CallNativeOp
        | OpCode::IntrinsicDirect
        | OpCode::LoadNativeGlobalIdx
        | OpCode::BuildMap
        | OpCode::Convert
        | OpCode::BytesLength => {
            crate::ops_build::exec_build_op(cx, op, code, ip, base, frame_idx, closure, first_reg)
        }
    }
}
