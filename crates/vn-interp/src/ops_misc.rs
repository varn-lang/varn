use super::hi;
use crate::reg_ops::enum_ops::exec_get_enum_tag;
use vn_core::OpCode;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

pub(crate) fn exec_misc_op(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
    closure: &vn_vm::closure::VmClosure,
) -> VmResult<()> {
    match op {
        OpCode::Try => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let err_reg = hi(w1) as u8;
            let offset_hi = vn_vm::exec::fetch::peek_word(code, *ip) as u32;
            let offset_lo = vn_vm::exec::fetch::peek_word_at(code, *ip, 1) as u32;
            let catch_offset = ((offset_hi << 16) | offset_lo) as usize;
            *ip += 2;
            let catch_ip = *ip + catch_offset;
            vn_vm::exec::exceptions::push_try(
                &mut cx.try_handlers,
                catch_ip,
                cx.frames.len(),
                err_reg,
            );
        }
        OpCode::PopTry => {
            vn_vm::exec::exceptions::pop_try(&mut cx.try_handlers);
        }
        OpCode::GetEnumName => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let v = cx.stack.box_reg(base, src);
            let name = (vn_vm::exec::advanced::get_enum_name(v, &mut cx.heap))?;
            (cx.stack.unbox_into_reg(base, first_reg, name))?;
        }
        OpCode::InstanceClass => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let value = cx.stack.box_reg(base, src);
            let id = vn_vm::exec::advanced::instance_class(value, &cx.heap);
            (cx.stack.unbox_into_reg(base, first_reg, id))?;
        }
        OpCode::ClassIdentity => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let value = cx.stack.box_reg(base, src);
            let id = vn_vm::exec::advanced::class_identity(value, &cx.heap);
            (cx.stack.unbox_into_reg(base, first_reg, id))?;
        }
        OpCode::ClosureFunction => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let value = cx.stack.box_reg(base, src);
            let function = vn_vm::exec::closures::closure_function(value, closure, &cx.heap);
            (cx.stack.unbox_into_reg(base, first_reg, function))?;
        }
        OpCode::GetEnumTag => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let v = cx.stack.box_reg(base, src);
            let tag = (exec_get_enum_tag(cx, v))?;
            (cx.stack.unbox_into_reg(base, first_reg, tag))?;
        }
        OpCode::Spawn => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let (dest, src) = (first_reg, hi(w1));

            let task_val = cx.stack.box_reg(base, src);
            let spawned = (cx.exec_spawn(task_val))?;
            (cx.stack.unbox_into_reg(base, dest, spawned))?;
        }
        OpCode::LoadStaticFn => {
            let proto_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            let val = (cx.make_closure(closure, proto_idx, base, std::iter::empty()))?;
            (cx.stack.unbox_into_reg(base, first_reg, val))?;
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
        | OpCode::ToString
        | OpCode::StrOwn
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
        | OpCode::StrConcat
        | OpCode::StrAppend
        | OpCode::StrLength
        | OpCode::StrSlice
        | OpCode::ArrayLength
        | OpCode::ArrayPush
        | OpCode::ArrayPop
        | OpCode::ArrayExtend
        | OpCode::WrapSpread
        | OpCode::MakeEnumVariant
        | OpCode::NewVariant
        | OpCode::Await
        | OpCode::GenFrame
        | OpCode::GenLoad
        | OpCode::GenStore
        | OpCode::GenSave
        | OpCode::GenRestore
        | OpCode::Throw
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
        | OpCode::Intrinsic
        | OpCode::CallSelf
        | OpCode::Nop
        | OpCode::ArrayGetIndex
        | OpCode::BytesGetIndex
        | OpCode::ArraySetIndex
        | OpCode::BytesSetIndex
        | OpCode::CallNativeOp
        | OpCode::CallNativeOpSpread
        | OpCode::IntrinsicDirect
        | OpCode::LoadNativeGlobalIdx
        | OpCode::BuildMap
        | OpCode::MapGetIndex
        | OpCode::MapSetIndex
        | OpCode::Convert
        | OpCode::BytesLength => {
            return Err(vn_vm::error::RuntimeError::new(
                "exec_misc_op called with a non-misc opcode",
            ));
        }
    }
    Ok(())
}
