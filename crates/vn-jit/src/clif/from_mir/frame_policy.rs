use super::store::is_heap;
use super::Ctx;
use vn_core::op_id::KnownOp;
use vn_core::FieldAccess;
use vn_types::mir::{MirInst, MirOp, MirProto};
use vn_types::register_meta::SlotKind;
use vn_types::ssa::{SsaOp, SsaTerm};
use vn_types::FunctionProto;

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

pub(super) fn runs_without_frame(proto: &FunctionProto, mir: &MirProto) -> bool {
    let calls_itself = mir
        .blocks
        .iter()
        .flat_map(|blk| &blk.insts)
        .any(|inst| matches!(inst.op.source(), Some(SsaOp::SelfCall { .. })));
    let whole = !calls_itself
        || (proto.upvalue_count == 0
            && proto.param_kinds.iter().all(|kind| !is_heap(*kind))
            && !is_heap(proto.return_kind)
            && mir.values.iter().all(|v| !is_heap(v.ty.slot_kind())));
    let widened = |kind: SlotKind| kind == SlotKind::F32;
    whole
        && !proto.param_kinds.iter().copied().any(widened)
        && !widened(proto.return_kind)
        && mir.blocks.iter().all(|blk| {
            !matches!(blk.term, SsaTerm::Throw(_))
                && blk.insts.iter().all(|inst| runs_bare(mir, inst))
        })
}

fn runs_bare(mir: &MirProto, inst: &MirInst) -> bool {
    let kind = |value| mir.value_ty(value);
    if let Some(op) = inst.op.source() {
        if matches!(op, SsaOp::This | SsaOp::LoadUpvalue { closure: None, .. }) {
            return true;
        }
        if let SsaOp::StoreUpvalue {
            closure: None,
            value,
            ..
        } = op
        {
            return !is_heap(kind(*value));
        }
        if let SsaOp::GetFixedField {
            object,
            access: FieldAccess::Compact(_),
            ..
        } = op
        {
            return kind(*object) == SlotKind::Ref;
        }
        if let SsaOp::SetFixedField {
            object,
            value,
            access: FieldAccess::Compact(field),
            ..
        } = op
        {
            return kind(*object) == SlotKind::Ref
                && super::props::stores_in_place(*field, kind(*value));
        }
    }
    let mut reaches_heap = inst.def().is_some_and(|dest| is_heap(kind(dest)));
    inst.op
        .for_each_use(|value| reaches_heap |= is_heap(kind(value)));
    !reaches_heap && !needs_frame(mir, &inst.op)
}

fn needs_frame(mir: &MirProto, op: &MirOp) -> bool {
    let op = match op {
        MirOp::Source(op) => op,
        MirOp::ArrayView { .. }
        | MirOp::RefreshView { .. }
        | MirOp::Covers { .. }
        | MirOp::Forward { .. } => return false,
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
