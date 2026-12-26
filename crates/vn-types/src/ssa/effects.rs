use super::{SsaBinOp, SsaOp, SsaUnOp};
use vn_core::op_id::KnownOp;
use vn_core::runtime_ops::RuntimeOp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Views {
    Kept,
    Lost,
    IfPlainMath,
    IfPlainConvert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effects {
    pub removable: bool,
    pub keeps_globals: bool,
    pub keeps_memory: bool,
    pub views: Views,
    pub stores_in_place: bool,
    pub suspends: bool,
}

impl Effects {
    const fn new(
        removable: bool,
        keeps_globals: bool,
        views: Views,
        stores_in_place: bool,
    ) -> Self {
        Self {
            removable,
            keeps_globals,
            keeps_memory: removable,
            views,
            stores_in_place,
            suspends: false,
        }
    }

    const fn suspending() -> Self {
        Self {
            suspends: true,
            ..Self::new(false, false, Views::Lost, false)
        }
    }

    const fn writing_nothing(self) -> Self {
        Self {
            keeps_memory: true,
            ..self
        }
    }
}

impl SsaOp {
    pub const fn is_constant(&self) -> bool {
        matches!(
            self,
            SsaOp::ConstInt(_)
                | SsaOp::ConstU64(_)
                | SsaOp::ConstF32(_)
                | SsaOp::ConstFloat(_)
                | SsaOp::ConstBool(_)
                | SsaOp::ConstStr(_)
                | SsaOp::ConstChar(_)
                | SsaOp::ConstDecimal(_)
                | SsaOp::ConstType(_)
                | SsaOp::ConstBigInt(_)
                | SsaOp::ConstNull
        )
    }

    pub fn effects(&self) -> Effects {
        match self {
            SsaOp::Binary { op, .. } => binary(*op),
            SsaOp::Unary { op, .. } => unary(*op),
            SsaOp::ConstInt(_)
            | SsaOp::ConstU64(_)
            | SsaOp::ConstF32(_)
            | SsaOp::ConstFloat(_)
            | SsaOp::ConstBool(_)
            | SsaOp::ConstNull
            | SsaOp::ArrayGetIndex { .. }
            | SsaOp::MapGetIndex { .. }
            | SsaOp::ArrayLength { .. }
            | SsaOp::StrLength { .. }
            | SsaOp::BytesLength { .. }
            | SsaOp::LoadUpvalue { .. }
            | SsaOp::IsNull { .. }
            | SsaOp::TypeTest { .. }
            | SsaOp::IsArray { .. }
            | SsaOp::GetEnumTag { .. }
            | SsaOp::InstanceClass { .. }
            | SsaOp::ClassIdentity { .. }
            | SsaOp::ClosureFunction { .. }
            | SsaOp::GetFixedField { .. }
            | SsaOp::LoadGlobal(_) => Effects::new(true, true, Views::Kept, false),
            SsaOp::ConstStr(_)
            | SsaOp::ConstChar(_)
            | SsaOp::ConstBigInt(_)
            | SsaOp::ConstDecimal(_)
            | SsaOp::ConstType(_)
            | SsaOp::LoadNativeGlobalIdx(_)
            | SsaOp::MakeClosure { .. }
            | SsaOp::KindOf { .. }
            | SsaOp::GetEnumName { .. } => Effects::new(true, true, Views::Lost, false),
            SsaOp::CallNativeOp { op_id, .. } => native(*op_id),
            SsaOp::SelfCall { .. }
            | SsaOp::Call { .. }
            | SsaOp::CallDirect { .. }
            | SsaOp::Try { .. }
            | SsaOp::PopTry
            | SsaOp::CatchParam
            | SsaOp::CloseUpvalues { .. }
            | SsaOp::ToString { .. }
            | SsaOp::BuildStr { .. }
            | SsaOp::GetProperty { .. }
            | SsaOp::GetSlotMethod { .. }
            | SsaOp::InterfaceGet { .. }
            | SsaOp::InterfaceSet { .. }
            | SsaOp::InterfaceInvoke { .. }
            | SsaOp::BindReceiver { .. }
            | SsaOp::SetProperty { .. }
            | SsaOp::GetIndex { .. }
            | SsaOp::SetIndex { .. }
            | SsaOp::MethodCall { .. }
            | SsaOp::InvokeSlot { .. }
            | SsaOp::ArrayPush { .. }
            | SsaOp::MakeClass { .. }
            | SsaOp::FreezeClass { .. }
            | SsaOp::DeclareLayout { .. }
            | SsaOp::DefineMember { .. }
            | SsaOp::GetSuper { .. }
            | SsaOp::GetSuperSlot { .. }
            | SsaOp::BuildArraySpread { .. }
            | SsaOp::BuildObjectSpread { .. }
            | SsaOp::ObjectMerge { .. }
            | SsaOp::ObjectRest { .. }
            | SsaOp::GetPropertyMaybe { .. }
            | SsaOp::SuperCall { .. }
            | SsaOp::SuperMethodCall { .. }
            | SsaOp::SuperInvokeSlot { .. }
            | SsaOp::ExtensionCall { .. }
            | SsaOp::CallNativeSpread { .. }
            | SsaOp::CallSpread { .. }
            | SsaOp::LoadModule { .. }
            | SsaOp::StoreModuleSlot { .. }
            | SsaOp::Spawn { .. }
            | SsaOp::GenFrame
            | SsaOp::GenLoad { .. }
            | SsaOp::GenStore { .. }
            | SsaOp::GenSave
            | SsaOp::GenRestore => Effects::new(false, false, Views::Lost, false),
            SsaOp::Await { .. } | SsaOp::Yield { .. } => Effects::suspending(),
            SsaOp::AllocInstance { .. }
            | SsaOp::MakeEnumVariant { .. }
            | SsaOp::NewVariant { .. }
            | SsaOp::BuildArray { .. }
            | SsaOp::BuildMap { .. }
            | SsaOp::BuildObject { .. }
            | SsaOp::This
            | SsaOp::BuildTuple { .. }
            | SsaOp::Range { .. } => Effects::new(true, false, Views::Lost, false),
            SsaOp::LoadGlobalIdx(_) => Effects::new(true, true, Views::Kept, true),
            SsaOp::BytesGetIndex { .. }
            | SsaOp::LoadCaptured { .. }
            | SsaOp::Cast { .. }
            | SsaOp::ModuleSlot { .. } => Effects::new(true, false, Views::Kept, false),
            SsaOp::ArraySetIndex { .. }
            | SsaOp::BytesSetIndex { .. }
            | SsaOp::MapSetIndex { .. } => Effects::new(false, true, Views::Kept, false),
            SsaOp::IntrinsicCall { .. } => Effects::new(false, false, Views::IfPlainMath, false),
            SsaOp::StoreGlobalIdx { .. } => Effects::new(false, false, Views::Kept, true),
            SsaOp::StoreCaptured { .. } | SsaOp::StoreGlobal { .. } => {
                Effects::new(false, false, Views::Kept, false)
            }
            SsaOp::AssertNotNull { .. } => {
                Effects::new(false, false, Views::Kept, false).writing_nothing()
            }
            SsaOp::StoreUpvalue { .. } => Effects::new(false, true, Views::Lost, false),
            SsaOp::Convert { conv, .. } => {
                Effects::new(!conv.can_fault(), false, Views::IfPlainConvert, false)
                    .writing_nothing()
            }
            SsaOp::SetFixedField { .. } => Effects::new(false, true, Views::Lost, true),
        }
    }
}

fn native(op_id: u64) -> Effects {
    let reads_text = [RuntimeOp::StrStep, RuntimeOp::CharOf]
        .iter()
        .any(|op| op.id() == op_id);
    if reads_text || KnownOp::of_id(op_id).is_some_and(KnownOp::only_reads) {
        return Effects::new(true, true, Views::Kept, false);
    }
    Effects::new(false, !may_call_back(op_id), Views::Lost, false)
}

fn may_call_back(op_id: u64) -> bool {
    if [RuntimeOp::StrIndex, RuntimeOp::Stamp]
        .iter()
        .any(|op| op.id() == op_id)
    {
        return false;
    }
    KnownOp::of_id(op_id).is_none_or(KnownOp::calls_back)
}

fn binary(op: SsaBinOp) -> Effects {
    match op {
        SsaBinOp::IntEq
        | SsaBinOp::IntNe
        | SsaBinOp::IntLt
        | SsaBinOp::IntLe
        | SsaBinOp::IntGt
        | SsaBinOp::IntGe
        | SsaBinOp::IntAnd
        | SsaBinOp::IntOr
        | SsaBinOp::IntXor
        | SsaBinOp::FloatAdd
        | SsaBinOp::FloatSub
        | SsaBinOp::FloatMul
        | SsaBinOp::FloatDiv
        | SsaBinOp::FloatEq
        | SsaBinOp::FloatNe
        | SsaBinOp::FloatLt
        | SsaBinOp::FloatLe
        | SsaBinOp::FloatGt
        | SsaBinOp::FloatGe
        | SsaBinOp::StrEq
        | SsaBinOp::StrNe
        | SsaBinOp::BitsEq
        | SsaBinOp::BitsNe => Effects::new(true, true, Views::Kept, false),
        SsaBinOp::FloatMod | SsaBinOp::FloatPow | SsaBinOp::StrConcat | SsaBinOp::StrAppend => {
            Effects::new(true, true, Views::Lost, false)
        }
        SsaBinOp::IntAdd
        | SsaBinOp::IntSub
        | SsaBinOp::IntMul
        | SsaBinOp::IntShl
        | SsaBinOp::IntShr
        | SsaBinOp::IntUshr => Effects::new(false, true, Views::Kept, false).writing_nothing(),
        SsaBinOp::IntDiv | SsaBinOp::IntMod | SsaBinOp::IntPow | SsaBinOp::U64(_) => {
            Effects::new(false, true, Views::Lost, false).writing_nothing()
        }
        SsaBinOp::Dyn(_) => Effects::new(false, true, Views::Lost, false),
    }
}

fn unary(op: SsaUnOp) -> Effects {
    match op {
        SsaUnOp::NegFloat | SsaUnOp::Not | SsaUnOp::BitNotInt => {
            Effects::new(true, true, Views::Kept, false)
        }
        SsaUnOp::NegInt => Effects::new(false, true, Views::Kept, false).writing_nothing(),
        SsaUnOp::StrOwn => Effects::new(true, true, Views::Lost, false),
        SsaUnOp::Dyn(_) => Effects::new(false, true, Views::Lost, false),
    }
}
