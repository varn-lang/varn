use super::*;

impl SsaOp {
    pub fn for_each_use_mut(&mut self, mut f: impl FnMut(&mut ValueId)) {
        match self {
            SsaOp::ConstInt(_)
            | SsaOp::ConstU64(_)
            | SsaOp::ConstF32(_)
            | SsaOp::ConstFloat(_)
            | SsaOp::ConstBool(_)
            | SsaOp::ConstNull
            | SsaOp::ConstStr(_)
            | SsaOp::ConstChar(_)
            | SsaOp::ConstBigInt(_)
            | SsaOp::ConstDecimal(_)
            | SsaOp::ConstType(_)
            | SsaOp::LoadGlobalIdx(_)
            | SsaOp::LoadNativeGlobalIdx(_)
            | SsaOp::PopTry
            | SsaOp::Try { .. }
            | SsaOp::CatchParam
            | SsaOp::GenFrame
            | SsaOp::GenSave
            | SsaOp::GenRestore
            | SsaOp::LoadCaptured { .. }
            | SsaOp::This
            | SsaOp::GetSuper { .. }
            | SsaOp::GetSuperSlot { .. }
            | SsaOp::LoadGlobal(_) => {}
            SsaOp::Binary { lhs, rhs, .. } => {
                f(lhs);
                f(rhs);
            }
            SsaOp::Unary { operand, .. }
            | SsaOp::Cast { operand }
            | SsaOp::Convert { operand, .. }
            | SsaOp::IsNull { operand }
            | SsaOp::KindOf { operand }
            | SsaOp::ToString { operand }
            | SsaOp::IsArray { operand }
            | SsaOp::GetEnumTag { operand }
            | SsaOp::InstanceClass { operand }
            | SsaOp::ClassIdentity { operand }
            | SsaOp::ClosureFunction { operand }
            | SsaOp::GetEnumName { operand }
            | SsaOp::ArrayLength { operand }
            | SsaOp::StrLength { operand }
            | SsaOp::BytesLength { operand }
            | SsaOp::AssertNotNull { operand }
            | SsaOp::Spawn { operand } => f(operand),
            SsaOp::AllocInstance { class, .. } => f(class),
            SsaOp::SelfCall { args } | SsaOp::SuperCall { args } => {
                args.iter_mut().for_each(&mut f)
            }
            SsaOp::SuperMethodCall { args, .. } | SsaOp::SuperInvokeSlot { args, .. } => {
                args.iter_mut().for_each(&mut f)
            }
            SsaOp::Call { callee, args, .. } | SsaOp::CallDirect { callee, args, .. } => {
                f(callee);
                args.iter_mut().for_each(&mut f);
            }
            SsaOp::ArrayGetIndex { object, index }
            | SsaOp::BytesGetIndex { object, index }
            | SsaOp::MapGetIndex { object, index }
            | SsaOp::GetIndex { object, index } => {
                f(object);
                f(index);
            }
            SsaOp::ArraySetIndex {
                object,
                index,
                value,
            }
            | SsaOp::BytesSetIndex {
                object,
                index,
                value,
            }
            | SsaOp::MapSetIndex {
                object,
                index,
                value,
            }
            | SsaOp::SetIndex {
                object,
                index,
                value,
            } => {
                f(object);
                f(index);
                f(value);
            }
            SsaOp::IntrinsicCall { object, args, .. }
            | SsaOp::CallNativeOp { object, args, .. } => {
                f(object);
                args.iter_mut().for_each(&mut f);
            }
            SsaOp::StoreGlobalIdx { value, .. }
            | SsaOp::StoreCaptured { value, .. }
            | SsaOp::StoreGlobal { value, .. }
            | SsaOp::StoreModuleSlot { value, .. } => f(value),
            SsaOp::LoadUpvalue { closure, .. } => {
                if let Some(closure) = closure {
                    f(closure);
                }
            }
            SsaOp::StoreUpvalue { closure, value, .. } => {
                if let Some(closure) = closure {
                    f(closure);
                }
                f(value);
            }
            SsaOp::MakeClosure { .. } => {}
            SsaOp::CloseUpvalues { .. } => {}
            SsaOp::TypeTest { value, class, .. } => {
                f(value);
                f(class);
            }
            SsaOp::BuildStr { parts } => parts.iter_mut().for_each(&mut f),
            SsaOp::BuildArray { elements, .. } | SsaOp::BuildTuple { elements } => {
                elements.iter_mut().for_each(&mut f)
            }
            SsaOp::BuildMap { pairs } => pairs.iter_mut().for_each(|(k, v)| {
                f(k);
                f(v);
            }),
            SsaOp::BuildObject { pairs } => pairs.iter_mut().for_each(|(_, v)| f(v)),
            SsaOp::GetProperty { object, .. }
            | SsaOp::GetSlotMethod { object, .. }
            | SsaOp::InterfaceGet { object, .. }
            | SsaOp::GetFixedField { object, .. }
            | SsaOp::ObjectRest { object, .. }
            | SsaOp::GetPropertyMaybe { object, .. }
            | SsaOp::ModuleSlot { object, .. } => f(object),
            SsaOp::BindReceiver { receiver, function } => {
                f(receiver);
                f(function);
            }
            SsaOp::SetProperty { object, value, .. }
            | SsaOp::InterfaceSet { object, value, .. }
            | SsaOp::SetFixedField { object, value, .. } => {
                f(object);
                f(value);
            }
            SsaOp::MethodCall { recv, args, .. }
            | SsaOp::InvokeSlot { recv, args, .. }
            | SsaOp::InterfaceInvoke { recv, args, .. }
            | SsaOp::ExtensionCall { recv, args, .. } => {
                f(recv);
                args.iter_mut().for_each(&mut f);
            }
            SsaOp::ArrayPush { array, value } => {
                f(array);
                f(value);
            }
            SsaOp::MakeEnumVariant { class, .. } => f(class),
            SsaOp::NewVariant {
                template, payload, ..
            } => {
                f(template);
                payload.iter_mut().for_each(&mut f);
            }
            SsaOp::MakeClass { super_class, .. } => {
                if let Some(s) = super_class {
                    f(s);
                }
            }
            SsaOp::FreezeClass { class } | SsaOp::DeclareLayout { class, .. } => f(class),
            SsaOp::DefineMember { class, member, .. } => {
                f(class);
                f(member);
            }
            SsaOp::BuildArraySpread { elements } => {
                elements.iter_mut().for_each(|e| f(&mut e.value))
            }
            SsaOp::BuildObjectSpread { parts, .. } => {
                parts.iter_mut().for_each(|p| f(&mut p.value))
            }
            SsaOp::ObjectMerge { target, source } => {
                f(target);
                f(source);
            }
            SsaOp::Range { start, end, .. } => {
                f(start);
                f(end);
            }
            SsaOp::CallNativeSpread { object, array, .. } => {
                f(object);
                f(array);
            }
            SsaOp::CallSpread {
                callee,
                receiver,
                args,
            } => {
                f(callee);
                receiver.iter_mut().for_each(&mut f);
                args.iter_mut().for_each(|e| f(&mut e.value));
            }
            SsaOp::LoadModule { .. } => {}
            SsaOp::Await { operand } | SsaOp::Yield { operand } => f(operand),
            SsaOp::GenLoad { frame, .. } => f(frame),
            SsaOp::GenStore { frame, value, .. } => {
                f(frame);
                f(value);
            }
        }
    }
}
