use super::*;

pub(crate) fn exec_str_op(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<()> {
    match op {
        OpCode::ToString => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let v = cx.stack.box_reg(base, src);
            let r = vn_vm::exec::strings::to_string(v, &mut cx.heap);
            cx.stack.unbox_into_reg(base, first_reg, r)?;
        }
        OpCode::StrOwn => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let v = cx.stack.box_reg(base, src);
            let r = vn_vm::exec::strings::str_own(v, &mut cx.heap);
            cx.stack.unbox_into_reg(base, first_reg, r)?;
        }
        OpCode::StrAppend => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let into = cx.stack.box_reg(base, hi(w1));
            let piece = cx.stack.box_reg(base, lo(w1));
            let r = vn_vm::exec::strings::str_append(into, piece, &mut cx.heap)?;
            cx.stack.unbox_into_reg(base, first_reg, r)?;
        }
        OpCode::StrConcat => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let a = cx.stack.box_reg(base, hi(w1));
            let b = cx.stack.box_reg(base, lo(w1));
            let r = vn_vm::exec::strings::str_concat(a, b, &mut cx.heap)?;
            cx.stack.unbox_into_reg(base, first_reg, r)?;
        }
        OpCode::BuildStr => {
            let count = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let mut parts = Vec::with_capacity(count);
            for i in 0..count {
                let reg_idx = hi(vn_vm::exec::fetch::peek_word_at(code, *ip, i));
                parts.push(cx.stack.box_reg(base, reg_idx));
            }
            *ip += count;
            let r = vn_vm::exec::strings::str_concat_parts(&parts, &mut cx.heap)?;
            cx.stack.unbox_into_reg(base, first_reg, r)?;
        }
        OpCode::StrLength => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let v = cx.stack.box_reg(base, src);
            let length = vn_vm::VmValue::from_int(cx.str_length(v));
            cx.stack.unbox_into_reg(base, first_reg, length)?;
        }
        OpCode::StrSlice => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let s = cx.stack.box_reg(base, hi(w1));
            let idx = cx.stack.box_reg(base, lo(w1));
            let r = cx.exec_str_slice(s, idx)?;
            cx.stack.unbox_into_reg(base, first_reg, r)?;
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
        | OpCode::NeqStr
        | OpCode::EqBool
        | OpCode::NeqBool
        | OpCode::EqChar
        | OpCode::NeqChar
        | OpCode::ModInt
        | OpCode::PowInt
        | OpCode::Intrinsic
        | OpCode::LoadStaticFn
        | OpCode::CallSelf
        | OpCode::Nop
        | OpCode::ArrayGetIndex
        | OpCode::BytesGetIndex
        | OpCode::ArraySetIndex
        | OpCode::BytesSetIndex
        | OpCode::CallNativeOp
        | OpCode::IntrinsicDirect
        | OpCode::LoadNativeGlobalIdx
        | OpCode::BuildMap
        | OpCode::MapGetIndex
        | OpCode::MapSetIndex
        | OpCode::Convert
        | OpCode::BytesLength => {
            return Err(vn_vm::error::RuntimeError::new(
                "mismatched opcode dispatcher: BytesLength",
            ));
        }
    }
    Ok(())
}
