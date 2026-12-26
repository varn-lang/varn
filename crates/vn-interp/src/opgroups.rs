macro_rules! literals_vars_ops {
    () => {
        OpCode::LoadGlobal
            | OpCode::StoreGlobal
            | OpCode::DefineGlobal
            | OpCode::LoadUpvalue
            | OpCode::LoadUpvalueOf
            | OpCode::StoreUpvalue
            | OpCode::StoreUpvalueOf
            | OpCode::CloseUpvalue
            | OpCode::LoadTrue
            | OpCode::LoadFalse
            | OpCode::LoadIntZero
            | OpCode::LoadIntOne
            | OpCode::LoadIntMinusOne
    };
}
pub(super) use literals_vars_ops;

macro_rules! math_cmp_ops {
    () => {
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
            | OpCode::Ushr
            | OpCode::Negate
            | OpCode::Not
            | OpCode::AddImm
            | OpCode::SubImm
            | OpCode::LtImm
            | OpCode::LteImm
            | OpCode::GtImm
            | OpCode::GteImm
            | OpCode::EqImm
            | OpCode::NeqImm
            | OpCode::AddInt
            | OpCode::SubInt
            | OpCode::MulInt
            | OpCode::DivInt
            | OpCode::ModInt
            | OpCode::PowInt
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
            | OpCode::Eq
            | OpCode::Neq
            | OpCode::Lt
            | OpCode::Lte
            | OpCode::Gt
            | OpCode::Gte
            | OpCode::ToString
            | OpCode::StrOwn
            | OpCode::StrConcat
            | OpCode::StrAppend
            | OpCode::BuildStr
            | OpCode::StrLength
            | OpCode::StrSlice
    };
}
pub(super) use math_cmp_ops;

macro_rules! control_call_ops {
    () => {
        OpCode::Jump
            | OpCode::Loop
            | OpCode::JumpIfFalse
            | OpCode::JumpIfTrue
            | OpCode::Return
            | OpCode::Call
            | OpCode::CallSelf
            | OpCode::CallMethod
            | OpCode::InvokeVirtual
            | OpCode::InvokeSlot
            | OpCode::IfaceInvoke
            | OpCode::SuperInvokeSlot
            | OpCode::CallSpread
    };
}
pub(super) use control_call_ops;

macro_rules! object_ops {
    () => {
        OpCode::MakeClosure
            | OpCode::GetProperty
            | OpCode::GetPropertyMaybe
            | OpCode::SetProperty
            | OpCode::GetFixedField
            | OpCode::SetFixedField
            | OpCode::GetSuper
            | OpCode::GetSlotMethod
            | OpCode::IfaceGet
            | OpCode::IfaceSet
            | OpCode::GetSuperSlot
            | OpCode::AssertNotNull
            | OpCode::DeclareLayout
            | OpCode::FreezeClass
            | OpCode::AllocInstance
            | OpCode::GetIndex
            | OpCode::SetIndex
            | OpCode::ArrayGetIndex
            | OpCode::BytesGetIndex
            | OpCode::ArraySetIndex
            | OpCode::BytesSetIndex
            | OpCode::BuildArray
            | OpCode::BuildTuple
            | OpCode::BuildObject
            | OpCode::BuildObjectWithShape
            | OpCode::ObjectRest
            | OpCode::ObjectMerge
            | OpCode::WrapSpread
            | OpCode::ArrayLength
            | OpCode::BytesLength
            | OpCode::ArrayPush
            | OpCode::ArrayPop
            | OpCode::ArrayExtend
            | OpCode::In
            | OpCode::TypeTest
            | OpCode::KindOf
            | OpCode::IsNull
            | OpCode::IsArray
            | OpCode::BuildMap
            | OpCode::MapGetIndex
            | OpCode::MapSetIndex
    };
}
pub(super) use object_ops;

macro_rules! class_ops {
    () => {
        OpCode::MakeClass
            | OpCode::Inherit
            | OpCode::Method
            | OpCode::DefineStatic
            | OpCode::DefineGetter
            | OpCode::DefineSetter
            | OpCode::DefineStaticGetter
            | OpCode::DefineStaticSetter
            | OpCode::BindMethod
    };
}
pub(super) use class_ops;
