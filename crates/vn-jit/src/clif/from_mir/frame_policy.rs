use super::store::is_heap;
use super::Ctx;
use vn_core::op_id::KnownOp;
use vn_core::FieldAccess;
use vn_types::mir::{MirInst, MirOp, MirProto, ViewKind};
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
        return !super::call::is_a_sealed_type_test(*op_id)
            && !KnownOp::of_id(*op_id).is_some_and(KnownOp::only_reads);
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
    let reads_its_closure = || {
        mir.blocks
            .iter()
            .flat_map(|blk| &blk.insts)
            .any(|inst| matches!(inst.op.source(), Some(SsaOp::This)))
    };
    let outlives_its_caller = proto.upvalue_count == 0;
    let enters_bare = (!calls_itself || (outlives_its_caller && !reads_its_closure()))
        && (!allocates(mir) || outlives_its_caller);
    enters_bare
        && mir.blocks.iter().all(|blk| {
            !matches!(blk.term, SsaTerm::Throw(_))
                && blk.insts.iter().all(|inst| runs_bare(mir, inst))
        })
}

pub(super) fn allocates(mir: &MirProto) -> bool {
    mir.blocks.iter().flat_map(|blk| &blk.insts).any(|inst| {
        matches!(
            inst.op.source(),
            Some(SsaOp::AllocInstance { .. } | SsaOp::NewVariant { .. })
        )
    })
}

pub(super) fn polls_on_entry(ctx: &Ctx<'_>) -> bool {
    ctx.activation == vn_jit_image::Activation::Native
        && ctx.collects
        && ctx
            .mir
            .blocks
            .iter()
            .flat_map(|blk| &blk.insts)
            .any(|inst| {
                matches!(inst.op.source(), Some(SsaOp::SelfCall { .. }))
                    || may_push_frame(ctx, &inst.op)
            })
}

fn runs_bare(mir: &MirProto, inst: &MirInst) -> bool {
    let kind = |value| mir.value_ty(value);
    if matches!(
        inst.op,
        MirOp::TextLoad { .. }
            | MirOp::ArrayView {
                kind: ViewKind::Text,
                ..
            }
    ) {
        return true;
    }
    if let MirOp::ArrayView { array, .. }
    | MirOp::ElementLoad { array, .. }
    | MirOp::ElementStore { array, .. } = &inst.op
    {
        return super::element::is_surely_indexable(mir, *array);
    }
    if let Some(op) = inst.op.source() {
        if matches!(
            op,
            SsaOp::This
                | SsaOp::SelfCall { .. }
                | SsaOp::ConstNull
                | SsaOp::StrLength { .. }
                | SsaOp::AllocInstance { .. }
                | SsaOp::NewVariant { .. }
                | SsaOp::LoadGlobalIdx(_)
                | SsaOp::IsNull { .. }
                | SsaOp::KindTest { .. }
                | SsaOp::TypeTest { .. }
                | SsaOp::ConstType(_)
                | SsaOp::LoadUpvalue { closure: None, .. }
                | SsaOp::GenLoad { .. }
                | SsaOp::GenStore { .. }
        ) {
            return true;
        }
        if let SsaOp::CallNativeOp { op_id, .. } = op {
            return super::call::is_a_sealed_type_test(*op_id);
        }
        if let SsaOp::ArrayLength { operand } = op {
            return super::element::is_surely_indexable(mir, *operand);
        }
        if let SsaOp::ArraySetIndex { object, index, .. } = op {
            return kind(*index) == SlotKind::Int
                && super::element::is_surely_indexable(mir, *object);
        }
        if let SsaOp::Cast { .. } = op
            && mir.is_certain_cast(inst.def())
        {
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
        if let SsaOp::GetFixedField { object, access, .. } = op {
            return match access {
                FieldAccess::Compact(_) => kind(*object) == SlotKind::Ref,
                FieldAccess::Record(_)
                | FieldAccess::Tuple(_)
                | FieldAccess::Variant(_)
                | FieldAccess::Slot => {
                    super::props::reads_a_plain_slot(mir, *object, *access, inst.def())
                }
            };
        }
        if let SsaOp::GetEnumTag { operand } = op {
            return super::heap::is_surely_an_enum(mir, *operand);
        }
        if let SsaOp::SetFixedField {
            object,
            access: FieldAccess::Compact(_),
            ..
        } = op
        {
            return kind(*object) == SlotKind::Ref;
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
        MirOp::ElementLoad { .. } | MirOp::ElementStore { .. } | MirOp::TextLoad { .. } => {
            return true;
        }
    };
    matches!(
        op,
        SsaOp::Call { .. }
            | SsaOp::CallDirect { .. }
            | SsaOp::CallNativeOp { .. }
            | SsaOp::MethodCall { .. }
            | SsaOp::InvokeSlot { .. }
            | SsaOp::InterfaceGet { .. }
            | SsaOp::InterfaceSet { .. }
            | SsaOp::InterfaceInvoke { .. }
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
            | SsaOp::IntrinsicCall { .. }
            | SsaOp::ArrayGetIndex { .. }
            | SsaOp::BytesGetIndex { .. }
            | SsaOp::ArraySetIndex { .. }
            | SsaOp::BytesSetIndex { .. }
            | SsaOp::LoadGlobal(_)
            | SsaOp::StoreGlobal { .. }
            | SsaOp::BuildTuple { .. }
            | SsaOp::BuildArraySpread { .. }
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
        if !mir.is_inline_convert(*operand, *conv)
            && mir.inline_narrow(*operand, *conv).is_none())
}
