use vn_core::OpCode;

pub(super) fn infix(op: OpCode) -> Option<&'static str> {
    use OpCode as O;
    Some(match op {
        O::Add | O::AddInt | O::AddFloat | O::AddImm | O::StrConcat | O::StrAppend => "+",
        O::Sub | O::SubInt | O::SubFloat | O::SubImm => "-",
        O::LtImm => "<",
        O::LteImm => "<=",
        O::GtImm => ">",
        O::GteImm => ">=",
        O::EqImm => "==",
        O::NeqImm => "!=",
        O::Mul | O::MulInt | O::MulFloat => "*",
        O::Div | O::DivInt | O::DivFloat => "/",
        O::Mod | O::ModInt | O::ModFloat => "%",
        O::Pow | O::PowInt | O::PowFloat => "**",
        O::BitAnd => "&",
        O::BitOr => "|",
        O::BitXor => "^",
        O::Shl => "<<",
        O::Shr => ">>",
        O::Ushr => ">>>",
        O::Eq | O::EqInt | O::EqFloat | O::EqStr | O::EqBool | O::EqChar => "==",
        O::Neq | O::NeqInt | O::NeqFloat | O::NeqStr | O::NeqBool | O::NeqChar => "!=",
        O::Lt | O::LtInt | O::LtFloat => "<",
        O::Lte | O::LteInt | O::LteFloat => "<=",
        O::Gt | O::GtInt | O::GtFloat => ">",
        O::Gte | O::GteInt | O::GteFloat => ">=",
        O::In => "in",
        O::TypeTest => "is",
        O::BinU64
        | O::LoadConst
        | O::LoadNull
        | O::LoadTrue
        | O::LoadFalse
        | O::LoadInt
        | O::Move
        | O::LoadGlobal
        | O::StoreGlobal
        | O::DefineGlobal
        | O::DefineGlobalIdx
        | O::LoadGlobalIdx
        | O::StoreGlobalIdx
        | O::LoadUpvalue
        | O::LoadUpvalueOf
        | O::StoreUpvalue
        | O::StoreUpvalueOf
        | O::CloseUpvalue
        | O::Negate
        | O::Not
        | O::ToString
        | O::StrOwn
        | O::Jump
        | O::JumpIfFalse
        | O::JumpIfTrue
        | O::Loop
        | O::Call
        | O::CallMethod
        | O::InvokeVirtual
        | O::InvokeSlot
        | O::IfaceGet
        | O::IfaceSet
        | O::IfaceInvoke
        | O::SuperInvokeSlot
        | O::CallSpread
        | O::Return
        | O::BuildArray
        | O::BuildTuple
        | O::BuildObject
        | O::BuildObjectWithShape
        | O::GetIndex
        | O::SetIndex
        | O::ObjectRest
        | O::ObjectMerge
        | O::GetProperty
        | O::GetPropertyMaybe
        | O::SetProperty
        | O::GetFixedField
        | O::SetFixedField
        | O::GetSuper
        | O::GetSlotMethod
        | O::GetSuperSlot
        | O::MakeClosure
        | O::MakeClass
        | O::Inherit
        | O::Method
        | O::DefineStatic
        | O::DefineGetter
        | O::DefineSetter
        | O::DefineStaticGetter
        | O::DefineStaticSetter
        | O::DeclareLayout
        | O::AllocInstance
        | O::FreezeClass
        | O::BindMethod
        | O::KindOf
        | O::IsNull
        | O::IsArray
        | O::AssertNotNull
        | O::StrLength
        | O::StrSlice
        | O::ArrayLength
        | O::ArrayPush
        | O::ArrayPop
        | O::ArrayExtend
        | O::WrapSpread
        | O::MakeEnumVariant
        | O::NewVariant
        | O::GetEnumTag
        | O::InstanceClass
        | O::ClassIdentity
        | O::ClosureFunction
        | O::GetEnumName
        | O::CallNativeOpSpread
        | O::Await
        | O::Spawn
        | O::GenFrame
        | O::GenLoad
        | O::GenStore
        | O::GenSave
        | O::GenRestore
        | O::Try
        | O::Throw
        | O::PopTry
        | O::LoadModule
        | O::LoadModuleSlot
        | O::StoreModuleSlot
        | O::InvokeRuntimeStatic
        | O::BuildStr
        | O::LoadIntZero
        | O::LoadIntOne
        | O::LoadIntMinusOne
        | O::Intrinsic
        | O::LoadStaticFn
        | O::CallSelf
        | O::Nop
        | O::ArrayGetIndex
        | O::BytesGetIndex
        | O::ArraySetIndex
        | O::BytesSetIndex
        | O::CallNativeOp
        | O::IntrinsicDirect
        | O::LoadNativeGlobalIdx
        | O::BuildMap
        | O::MapGetIndex
        | O::MapSetIndex
        | O::Convert
        | O::BytesLength => return None,
    })
}
