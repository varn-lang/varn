use crate::modules::op_load_module;
use crate::modules::op_load_module_slot;
use crate::modules::op_store_module_slot;
use vn_core::OpCode;
use vn_vm::closure::VmClosure;
use vn_vm::error::{RuntimeError, VmResult};
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::value::VmValue;

pub(crate) fn exec_get_enum_tag(cx: &mut ExecCtx, v: VmValue) -> VmResult<VmValue> {
    match v.is_heap().then(|| cx.heap.get(v.as_heap())).flatten() {
        Some(vn_vm::heap::HeapObj::EnumVariant(ev)) => Ok(VmValue::from_i32(ev.tag() as i32)),
        Some(
            vn_vm::heap::HeapObj::Str(_)
            | vn_vm::heap::HeapObj::Array(_)
            | vn_vm::heap::HeapObj::Tuple(_)
            | vn_vm::heap::HeapObj::Object(_)
            | vn_vm::heap::HeapObj::Buffer(_)
            | vn_vm::heap::HeapObj::Module(_)
            | vn_vm::heap::HeapObj::FrozenModule(_)
            | vn_vm::heap::HeapObj::VmClosure(_)
            | vn_vm::heap::HeapObj::Class(_)
            | vn_vm::heap::HeapObj::NativeFn(..)
            | vn_vm::heap::HeapObj::BoundMethod(_)
            | vn_vm::heap::HeapObj::Map(_)
            | vn_vm::heap::HeapObj::Set(_)
            | vn_vm::heap::HeapObj::Task(_)
            | vn_vm::heap::HeapObj::TaskHandle(_)
            | vn_vm::heap::HeapObj::Range(_)
            | vn_vm::heap::HeapObj::BigInt(_)
            | vn_vm::heap::HeapObj::Decimal(_)
            | vn_vm::heap::HeapObj::Generator(_)
            | vn_vm::heap::HeapObj::Spread(_)
            | vn_vm::heap::HeapObj::Upvalue(_),
        )
        | None => Ok(VmValue::from_i32(0)),
    }
}

pub(crate) fn exec_module_op_reg(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<()> {
    match op {
        OpCode::LoadModule => {
            op_load_module(cx, code, ip, closure, frame_idx, first_reg)?;
        }
        OpCode::LoadModuleSlot => {
            op_load_module_slot(cx, code, ip, frame_idx, first_reg)?;
        }
        OpCode::StoreModuleSlot => {
            op_store_module_slot(cx, code, ip, frame_idx, first_reg)?;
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
        | OpCode::BytesLength => {}
    }
    cx.frames[frame_idx].ip = *ip;
    Ok(())
}

pub(crate) fn exec_invoke_runtime_static_reg(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
) -> VmResult<()> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let method_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let w3 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let w4 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let dest = (w1 >> 8) as usize;
    let arg_count = (w3 >> 8) as usize;
    let arg_start = (w3 & 0xFF) as usize;
    let end_reg = (w4 >> 8) as usize;
    let flag = w4 & 0xFF;

    let name_nv = closure.constants[method_idx];
    let name = cx.heap.str_val(name_nv).ok_or_else(|| {
        RuntimeError::new(format!(
            "InvokeRuntimeStatic: const[{}] not a string",
            method_idx
        ))
    })?;

    if arg_count == 2 {
        let s = cx.stack.box_reg(base, arg_start);
        let e = cx.stack.box_reg(base, end_reg);
        cx.stage.clear();
        cx.stage.push(s);
        cx.stage.push(e);
    } else {
        cx.stage.clear();
        for i in 0..arg_count {
            cx.stage.push(cx.stack.box_reg(base, arg_start + i));
        }
    }

    let result =
        vn_vm::exec::method_bind::invoke_runtime_static(&name, &mut cx.stage, &mut cx.heap, flag)?;
    cx.stage.clear();
    cx.stack.unbox_into_reg(base, dest, result)?;
    cx.frames[frame_idx].ip = *ip;
    Ok(())
}
