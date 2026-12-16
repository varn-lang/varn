use vn_core::OpCode;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::value::VmValue;

pub(crate) fn exec_native_op(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    frame_idx: usize,
    first_reg: usize,
    closure: &vn_vm::closure::VmClosure,
) -> VmResult<()> {
    let base = cx.frames[frame_idx].base;
    match op {
        OpCode::Intrinsic => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let wire_byte = (w1 >> 8) as u8;

            let arg_count = (w1 & 0xFF) as usize;

            let args_start = first_reg;

            let result = if arg_count <= 16 {
                let mut buf = [VmValue::null(); 16];
                for (i, slot) in buf.iter_mut().take(arg_count).enumerate() {
                    *slot = cx.stack.box_reg(base, args_start + i);
                }
                (vn_vm::exec::intrinsics::dispatch(wire_byte, &buf[..arg_count]))?
            } else {
                let boxed = cx.stack.box_range(base, args_start, arg_count);
                (vn_vm::exec::intrinsics::dispatch(wire_byte, &boxed))?
            };
            (cx.store_call_result(frame_idx, first_reg, result))?;
        }

        OpCode::IntrinsicDirect => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let src = (w1 >> 8) as usize;
            let wire_byte = (w1 & 0xFF) as u8;
            let x = cx.stack.box_reg(base, src);
            let result = (vn_vm::exec::intrinsics::dispatch_unary(wire_byte, x))?;
            (cx.store_call_result(frame_idx, first_reg, result))?;
        }

        OpCode::CallNativeOp | OpCode::CallNativeOpSpread => {
            let cidx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            let total = vn_vm::exec::fetch::peek_word_at(code, *ip, 1) as usize;
            *ip += 2;

            let op_id = match closure.proto.chunk.constants.get(cidx) {
                Some(vn_types::chunk::PoolEntry::Literal(vn_types::chunk::Literal::Int(i))) => {
                    *i as u64
                }
                Some(vn_types::chunk::PoolEntry::Literal(
                    vn_types::chunk::Literal::Null
                    | vn_types::chunk::Literal::Bool(_)
                    | vn_types::chunk::Literal::Float(_)
                    | vn_types::chunk::Literal::Str(_)
                    | vn_types::chunk::Literal::BigInt(_)
                    | vn_types::chunk::Literal::Decimal(_)
                    | vn_types::chunk::Literal::Char(_)
                    | vn_types::chunk::Literal::U64(_)
                    | vn_types::chunk::Literal::F32(_)
                    | vn_types::chunk::Literal::Type(_),
                ))
                | Some(vn_types::chunk::PoolEntry::Function(_))
                | Some(vn_types::chunk::PoolEntry::Shape(_))
                | Some(vn_types::chunk::PoolEntry::Layout(_))
                | Some(vn_types::chunk::PoolEntry::Variant(_))
                | None => {
                    return Err(vn_vm::error::RuntimeError::new(format!(
                        "CallNativeOp: const {cidx} is not an op-id"
                    )))
                }
            };
            let f = (vn_vm::exec::contract::native_op(op_id).ok_or_else(|| {
                vn_vm::error::RuntimeError::new(format!("CallNativeOp: unknown op-id {op_id}"))
            }))?;
            let mask = vn_vm::native_provider::natives()
                .find_entry(op_id)
                .map(|e| e.capability_mask)
                .unwrap_or(0);
            let receiver = cx.stack.box_reg(base, first_reg);

            let result = if op == OpCode::CallNativeOpSpread {
                let staged: Vec<_> = (0..total - 1)
                    .map(|i| cx.stack.box_reg(base, first_reg + 1 + i))
                    .collect();
                let mut expanded = Vec::with_capacity(staged.len());
                vn_vm::exec::calls::expand_spread_args(&mut cx.heap, staged, &mut expanded);
                (cx.call_native_with_receiver(
                    f,
                    mask,
                    receiver,
                    vn_vm::exec::method_args::MethodArgs::Boxed(&expanded),
                ))?
            } else {
                (cx.call_native_with_receiver(
                    f,
                    mask,
                    receiver,
                    vn_vm::exec::method_args::MethodArgs::Regs {
                        base,
                        start: first_reg + 1,
                        count: total - 1,
                    },
                ))?
            };
            (cx.store_call_result(frame_idx, first_reg, result))?;
        }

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
        | OpCode::StoreUpvalue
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
        | OpCode::IfaceGet
        | OpCode::IfaceSet
        | OpCode::IfaceInvoke
        | OpCode::SuperInvokeSlot
        | OpCode::CallSpread
        | OpCode::Return
        | OpCode::BuildArray
        | OpCode::BuildTuple
        | OpCode::BuildObject
        | OpCode::BuildObjectWithShape
        | OpCode::GetIndex
        | OpCode::SetIndex
        | OpCode::ObjectRest
        | OpCode::ObjectKeys
        | OpCode::ObjectMerge
        | OpCode::GetProperty
        | OpCode::GetSlotMethod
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
        | OpCode::StrLength
        | OpCode::StrSlice
        | OpCode::ArrayLength
        | OpCode::ArrayPush
        | OpCode::ArrayPop
        | OpCode::ArrayExtend
        | OpCode::WrapSpread
        | OpCode::MakeEnumVariant
        | OpCode::GetEnumTag
        | OpCode::GetEnumName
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
        | OpCode::LoadStaticFn
        | OpCode::CallSelf
        | OpCode::Nop
        | OpCode::ArrayGetIndex
        | OpCode::BytesGetIndex
        | OpCode::ArraySetIndex
        | OpCode::BytesSetIndex
        | OpCode::LoadNativeGlobalIdx
        | OpCode::BuildMap
        | OpCode::MapGetIndex
        | OpCode::MapSetIndex
        | OpCode::Convert
        | OpCode::BytesLength => {
            return Err(vn_vm::error::RuntimeError::new(
                "exec_native_op called with a non-native opcode",
            ));
        }
    }
    Ok(())
}
