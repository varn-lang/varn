use super::Ctx;
use vn_core::op_id::KnownOp;
use vn_types::mir::{MirOp, MirProto};
use vn_types::ssa::SsaOp;

pub(super) fn may_push_frame(ctx: &Ctx<'_>, op: &MirOp) -> bool {
    let Some(op) = op.source() else {
        return false;
    };
    if let SsaOp::SelfCall { .. } = op {
        return ctx.frame.is_some();
    }
    if let SsaOp::CallNativeOp { op_id, .. } = op {
        return !KnownOp::of_id(*op_id).is_some_and(KnownOp::only_reads);
    }
    matches!(
        op,
        SsaOp::Call { .. }
            | SsaOp::CallDirect { .. }
            | SsaOp::MethodCall { .. }
            | SsaOp::InvokeSlot { .. }
            | SsaOp::InterfaceGet { .. }
            | SsaOp::InterfaceSet { .. }
            | SsaOp::InterfaceInvoke { .. }
            | SsaOp::SuperCall { .. }
            | SsaOp::SuperMethodCall { .. }
            | SsaOp::SuperInvokeSlot { .. }
            | SsaOp::ExtensionCall { .. }
            | SsaOp::CallSpread { .. }
            | SsaOp::CallNativeSpread { .. }
            | SsaOp::GetProperty { .. }
            | SsaOp::SetProperty { .. }
            | SsaOp::GetIndex { .. }
            | SsaOp::SetIndex { .. }
            | SsaOp::MapSetIndex { .. }
            | SsaOp::GetPropertyMaybe { .. }
            | SsaOp::BuildObjectSpread { .. }
            | SsaOp::Spawn { .. }
            | SsaOp::LoadModule { .. }
            | SsaOp::Await { .. }
    )
}

pub(super) fn needs_frame(mir: &MirProto, op: &MirOp) -> bool {
    let op = match op {
        MirOp::Source(op) => op,
        MirOp::ArrayView { .. } | MirOp::Covers { .. } | MirOp::Forward { .. } => return false,
        MirOp::ElementLoad { .. } | MirOp::ElementStore { .. } => return true,
    };
    matches!(
        op,
        SsaOp::Call { .. }
            | SsaOp::CallDirect { .. }
            | SsaOp::AllocInstance { .. }
            | SsaOp::CallNativeOp { .. }
            | SsaOp::MethodCall { .. }
            | SsaOp::InvokeSlot { .. }
            | SsaOp::InterfaceGet { .. }
            | SsaOp::InterfaceSet { .. }
            | SsaOp::InterfaceInvoke { .. }
            | SsaOp::LoadGlobalIdx(_)
            | SsaOp::LoadNativeGlobalIdx(_)
            | SsaOp::StoreGlobalIdx { .. }
            | SsaOp::MakeClosure { .. }
            | SsaOp::LoadCaptured { .. }
            | SsaOp::StoreCaptured { .. }
            | SsaOp::LoadUpvalue(_)
            | SsaOp::StoreUpvalue { .. }
            | SsaOp::CloseUpvalues { .. }
            | SsaOp::Try { .. }
            | SsaOp::PopTry
            | SsaOp::CatchParam
            | SsaOp::MakeEnumVariant { .. }
            | SsaOp::NewVariant { .. }
            | SsaOp::IntrinsicCall { .. }
            | SsaOp::ArrayGetIndex { .. }
            | SsaOp::BytesGetIndex { .. }
            | SsaOp::ArraySetIndex { .. }
            | SsaOp::BytesSetIndex { .. }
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
            | SsaOp::ExtensionCall { .. }
            | SsaOp::CallSpread { .. }
            | SsaOp::CallNativeSpread { .. }
            | SsaOp::LoadModule { .. }
            | SsaOp::ModuleSlot { .. }
            | SsaOp::StoreModuleSlot { .. }
            | SsaOp::Await { .. }
            | SsaOp::Spawn { .. }
            | SsaOp::GenSave
            | SsaOp::GenRestore
    ) || matches!(op, SsaOp::Convert { operand, conv }
        if !mir.is_inline_convert(*operand, *conv))
}
