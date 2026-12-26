use crate::ssa::ir::SsaFunc;
use rustc_hash::FxHashSet;
use vn_tir::BackendTy;
use vn_types::ssa::SsaOp;

pub fn run(func: &mut SsaFunc) -> bool {
    let mut changed = false;
    let mut array_values: FxHashSet<u32> = FxHashSet::default();
    let mut map_values: FxHashSet<u32> = FxHashSet::default();

    for (i, vdef) in func.values.iter().enumerate() {
        if matches!(vdef.ty, BackendTy::Array(_)) {
            array_values.insert(i as u32);
        }
        if matches!(vdef.ty, BackendTy::Map(..)) {
            map_values.insert(i as u32);
        }
    }

    for block in &func.blocks {
        for inst in &block.insts {
            if let Some(d) = inst.dest
                && matches!(inst.kind, SsaOp::BuildArray { .. })
            {
                array_values.insert(d.0);
            }
            if let Some(d) = inst.dest
                && matches!(inst.kind, SsaOp::BuildMap { .. })
            {
                map_values.insert(d.0);
            }
        }
    }

    if array_values.is_empty() && map_values.is_empty() {
        return false;
    }

    for block in &mut func.blocks {
        for inst in &mut block.insts {
            match &inst.kind {
                SsaOp::GetIndex { object, index } if array_values.contains(&object.0) => {
                    inst.kind = SsaOp::ArrayGetIndex {
                        object: *object,
                        index: *index,
                    };
                    changed = true;
                }
                SsaOp::SetIndex {
                    object,
                    index,
                    value,
                } if array_values.contains(&object.0) => {
                    inst.kind = SsaOp::ArraySetIndex {
                        object: *object,
                        index: *index,
                        value: *value,
                    };
                    changed = true;
                }
                SsaOp::GetIndex { object, index } if map_values.contains(&object.0) => {
                    inst.kind = SsaOp::MapGetIndex {
                        object: *object,
                        index: *index,
                    };
                    changed = true;
                }
                SsaOp::CallNativeOp {
                    object,
                    args,
                    op_id,
                } if *op_id == vn_core::op_id::KnownOp::MapGet.id()
                    && args.len() == 1
                    && map_values.contains(&object.0) =>
                {
                    inst.kind = SsaOp::MapGetIndex {
                        object: *object,
                        index: args[0],
                    };
                    changed = true;
                }
                SsaOp::SetIndex {
                    object,
                    index,
                    value,
                } if map_values.contains(&object.0) => {
                    inst.kind = SsaOp::MapSetIndex {
                        object: *object,
                        index: *index,
                        value: *value,
                    };
                    changed = true;
                }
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
                | SsaOp::Binary { .. }
                | SsaOp::Unary { .. }
                | SsaOp::KindOf { .. }
                | SsaOp::LoadGlobal(_)
                | SsaOp::LoadGlobalIdx(_)
                | SsaOp::LoadNativeGlobalIdx(_)
                | SsaOp::LoadUpvalue { .. }
                | SsaOp::StoreGlobal { .. }
                | SsaOp::StoreGlobalIdx { .. }
                | SsaOp::StoreUpvalue { .. }
                | SsaOp::Call { .. }
                | SsaOp::CallDirect { .. }
                | SsaOp::AllocInstance { .. }
                | SsaOp::SelfCall { .. }
                | SsaOp::GetProperty { .. }
                | SsaOp::GetSlotMethod { .. }
                | SsaOp::BindReceiver { .. }
                | SsaOp::GetFixedField { .. }
                | SsaOp::GetIndex { .. }
                | SsaOp::ArrayGetIndex { .. }
                | SsaOp::BytesGetIndex { .. }
                | SsaOp::MapGetIndex { .. }
                | SsaOp::SetProperty { .. }
                | SsaOp::SetFixedField { .. }
                | SsaOp::SetIndex { .. }
                | SsaOp::ArraySetIndex { .. }
                | SsaOp::BytesSetIndex { .. }
                | SsaOp::MapSetIndex { .. }
                | SsaOp::ArrayPush { .. }
                | SsaOp::ObjectMerge { .. }
                | SsaOp::MethodCall { .. }
                | SsaOp::InvokeSlot { .. }
                | SsaOp::InterfaceGet { .. }
                | SsaOp::InterfaceSet { .. }
                | SsaOp::InterfaceInvoke { .. }
                | SsaOp::IsNull { .. }
                | SsaOp::TypeTest { .. }
                | SsaOp::Cast { .. }
                | SsaOp::Convert { .. }
                | SsaOp::BuildArray { .. }
                | SsaOp::BuildTuple { .. }
                | SsaOp::BuildObject { .. }
                | SsaOp::BuildMap { .. }
                | SsaOp::ObjectRest { .. }
                | SsaOp::ToString { .. }
                | SsaOp::BuildStr { .. }
                | SsaOp::MakeClosure { .. }
                | SsaOp::LoadCaptured { .. }
                | SsaOp::StoreCaptured { .. }
                | SsaOp::MakeClass { .. }
                | SsaOp::DeclareLayout { .. }
                | SsaOp::FreezeClass { .. }
                | SsaOp::DefineMember { .. }
                | SsaOp::MakeEnumVariant { .. }
                | SsaOp::NewVariant { .. }
                | SsaOp::Try { .. }
                | SsaOp::PopTry
                | SsaOp::CatchParam
                | SsaOp::CloseUpvalues { .. }
                | SsaOp::LoadModule { .. }
                | SsaOp::StoreModuleSlot { .. }
                | SsaOp::Await { .. }
                | SsaOp::Spawn { .. }
                | SsaOp::Yield { .. }
                | SsaOp::GenFrame
                | SsaOp::GenLoad { .. }
                | SsaOp::GenStore { .. }
                | SsaOp::GenSave
                | SsaOp::GenRestore
                | SsaOp::IntrinsicCall { .. }
                | SsaOp::CallNativeOp { .. }
                | SsaOp::AssertNotNull { .. }
                | SsaOp::GetPropertyMaybe { .. }
                | SsaOp::ModuleSlot { .. }
                | SsaOp::GetEnumTag { .. }
                | SsaOp::InstanceClass { .. }
                | SsaOp::ClassIdentity { .. }
                | SsaOp::ClosureFunction { .. }
                | SsaOp::GetEnumName { .. }
                | SsaOp::IsArray { .. }
                | SsaOp::StrLength { .. }
                | SsaOp::ArrayLength { .. }
                | SsaOp::BytesLength { .. }
                | SsaOp::This
                | SsaOp::Range { .. }
                | SsaOp::GetSuper { .. }
                | SsaOp::GetSuperSlot { .. }
                | SsaOp::SuperCall { .. }
                | SsaOp::SuperMethodCall { .. }
                | SsaOp::SuperInvokeSlot { .. }
                | SsaOp::ExtensionCall { .. }
                | SsaOp::CallSpread { .. }
                | SsaOp::CallNativeSpread { .. }
                | SsaOp::BuildArraySpread { .. }
                | SsaOp::BuildObjectSpread { .. } => {}
            }
        }
    }

    changed
}
