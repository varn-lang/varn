use vn_core::OpCode;
use vn_types::UpvalueSource;
use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;

use super::{hi, lo};
use crate::ops_build::exec_build_op;
use crate::reg_ops::get_property_reg::exec_get_property_reg;
use crate::reg_ops::misc_ops::exec_array_get_index;
use crate::reg_ops::misc_ops::exec_array_set_index;
use crate::reg_ops::misc_ops::exec_assert_not_null;
use crate::reg_ops::misc_ops::exec_bytes_get_index;
use crate::reg_ops::misc_ops::exec_bytes_set_index;
use crate::reg_ops::misc_ops::exec_get_fixed_field;
use crate::reg_ops::misc_ops::exec_get_index;
use crate::reg_ops::misc_ops::exec_get_super_reg;
use crate::reg_ops::misc_ops::exec_get_super_slot_reg;
use crate::reg_ops::misc_ops::exec_map_get_index;
use crate::reg_ops::misc_ops::exec_map_set_index;
use crate::reg_ops::misc_ops::exec_set_fixed_field;
use crate::reg_ops::misc_ops::exec_set_index;

pub(super) enum ObjectFlow {
    ContinueInstruction,
    ContinueFrame,
}

#[inline(always)]
pub(crate) fn exec_objects_collections_op(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<Option<ObjectFlow>> {
    match op {
        OpCode::MakeClosure => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            let proto_idx = vn_vm::exec::fetch::peek_word_at(code, *ip, 1) as usize;
            let (dest, uv_count) = (hi(w1), lo(w1));
            let descs = &code[*ip + 2..*ip + 2 + uv_count];
            *ip += 2 + uv_count;
            let upvalues = descs.iter().map(|&w| UpvalueSource::from_bytecode(w));
            let val = cx.make_closure(closure, proto_idx, base, upvalues)?;
            cx.stack.unbox_into_reg(base, dest, val)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::GetProperty => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let obj_reg = hi(w1);
            let cs_idx = lo(w1);
            let name_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            cx.frames[frame_idx].ip = *ip;
            let obj = cx.stack.box_reg(base, obj_reg);
            let jumped = exec_get_property_reg(
                cx, obj, name_idx, cs_idx, first_reg, base, frame_idx, closure,
            )?;
            if jumped {
                return Ok(Some(ObjectFlow::ContinueFrame));
            }
            let frame_idx2 = cx.frames.len() - 1;
            *ip = cx.frames[frame_idx2].ip;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::GetSlotMethod => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let obj_reg = hi(w1);
            let slot = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            cx.frames[frame_idx].ip = *ip;
            let obj = cx.stack.box_reg(base, obj_reg);
            let val = vn_vm::exec::method_bind::slot_method_bound(obj, slot, &mut cx.heap)?;
            cx.stack.unbox_into_reg(base, first_reg, val)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::GetPropertyMaybe => {
            let obj_reg = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let name_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            let obj = cx.stack.box_reg(base, obj_reg);
            let name_nv = closure.constants[name_idx];
            let name = cx.heap.str_val(name_nv).unwrap_or_else(|| {
                closure.proto.chunk.constants[name_idx]
                    .as_str()
                    .unwrap_or("")
                    .into()
            });
            let result = vn_vm::exec::props::get_property_maybe(obj, &name, &mut cx.heap);
            cx.stack.unbox_into_reg(base, first_reg, result)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::SetProperty => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let val_reg = hi(w1);
            let cs_idx = lo(w1);
            let name_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            let obj_reg = first_reg;
            cx.frames[frame_idx].ip = *ip;
            let obj = cx.stack.box_reg(base, obj_reg);
            let val = cx.stack.box_reg(base, val_reg);
            let jumped =
                cx.exec_set_property_reg(obj, val, name_idx, cs_idx, base, frame_idx, closure)?;
            if jumped {
                return Ok(Some(ObjectFlow::ContinueFrame));
            }
            let frame_idx2 = cx.frames.len() - 1;
            *ip = cx.frames[frame_idx2].ip;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::GetFixedField => {
            let obj_reg = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            let tag = (vn_vm::exec::fetch::peek_word(code, *ip) & 0xFF) as u8;
            *ip += 1;
            let slot = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            let offset = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let obj = cx.stack.box_reg(base, obj_reg);
            let r = exec_get_fixed_field(cx, obj, slot, offset, tag)?;
            cx.stack.unbox_into_reg(base, first_reg, r)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::SetFixedField => {
            let val_reg = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            let tag = (vn_vm::exec::fetch::peek_word(code, *ip) & 0xFF) as u8;
            *ip += 1;
            let slot = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            let offset = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let obj = cx.stack.box_reg(base, first_reg);
            let val = cx.stack.box_reg(base, val_reg);
            exec_set_fixed_field(cx, obj, slot, offset, tag, val)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::GetSuper => {
            let name_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;

            let this_val = cx.stack.box_reg(base, 0);
            cx.frames[frame_idx].ip = *ip;
            let val = exec_get_super_reg(cx, this_val, name_idx, frame_idx, closure)?;
            let frame_idx2 = cx.frames.len() - 1;
            cx.stack.unbox_into_reg(base, first_reg, val)?;
            *ip = cx.frames[frame_idx2].ip;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::GetSuperSlot => {
            let slot = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;

            let this_val = cx.stack.box_reg(base, 0);
            cx.frames[frame_idx].ip = *ip;
            let val = exec_get_super_slot_reg(cx, this_val, slot, frame_idx, closure)?;
            let frame_idx2 = cx.frames.len() - 1;
            cx.stack.unbox_into_reg(base, first_reg, val)?;
            *ip = cx.frames[frame_idx2].ip;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::AssertNotNull => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let src = hi(w1);
            let v = cx.stack.box_reg(base, src);
            exec_assert_not_null(v)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::AllocInstance => {
            let class = cx
                .stack
                .box_reg(base, hi(vn_vm::exec::fetch::peek_word(code, *ip)));
            *ip += 1;
            let instance = vn_vm::exec::class::op_alloc_instance(class, &mut cx.heap)?;
            cx.stack.unbox_into_reg(base, first_reg, instance)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::DeclareLayout => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let layout_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            let class = cx.stack.box_reg(base, hi(w1));
            let layout = vn_vm::exec::class::pool_layout(&closure.proto, layout_idx)?;
            vn_vm::exec::class::op_declare_layout(class, layout, &mut cx.heap)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::FreezeClass => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let class = cx.stack.box_reg(base, hi(w1));
            vn_vm::exec::class::op_freeze_class(class, &cx.heap)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::GetIndex => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let obj_reg = hi(w1);
            let idx_reg = lo(w1);
            let obj = cx.stack.box_reg(base, obj_reg);
            let key_nv = cx.stack.box_reg(base, idx_reg);
            let result = exec_get_index(cx, obj, key_nv)?;
            cx.stack.unbox_into_reg(base, first_reg, result)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::ArrayGetIndex => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let obj_reg = hi(w1);
            let idx_reg = lo(w1);
            let obj = cx.stack.box_reg(base, obj_reg);
            let key_nv = cx.stack.box_reg(base, idx_reg);
            let result = exec_array_get_index(cx, obj, key_nv)?;
            cx.stack.unbox_into_reg(base, first_reg, result)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::BytesGetIndex => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let obj_reg = hi(w1);
            let idx_reg = lo(w1);
            let obj = cx.stack.box_reg(base, obj_reg);
            let key_nv = cx.stack.box_reg(base, idx_reg);
            let result = exec_bytes_get_index(cx, obj, key_nv)?;
            cx.stack.unbox_into_reg(base, first_reg, result)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::MapGetIndex => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let obj_reg = hi(w1);
            let idx_reg = lo(w1);
            let obj = cx.stack.box_reg(base, obj_reg);
            let key_nv = cx.stack.box_reg(base, idx_reg);
            let result = exec_map_get_index(cx, obj, key_nv)?;
            cx.stack.unbox_into_reg(base, first_reg, result)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::SetIndex => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let idx_reg = hi(w1);
            let val_reg = lo(w1);
            let obj = cx.stack.box_reg(base, first_reg);
            let idx = cx.stack.box_reg(base, idx_reg);
            let val = cx.stack.box_reg(base, val_reg);
            exec_set_index(cx, obj, idx, val)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::ArraySetIndex => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let idx_reg = hi(w1);
            let val_reg = lo(w1);
            let obj = cx.stack.box_reg(base, first_reg);
            let idx = cx.stack.box_reg(base, idx_reg);
            let val = cx.stack.box_reg(base, val_reg);
            exec_array_set_index(cx, obj, idx, val)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::BytesSetIndex => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let idx_reg = hi(w1);
            let val_reg = lo(w1);
            let obj = cx.stack.box_reg(base, first_reg);
            let idx = cx.stack.box_reg(base, idx_reg);
            let val = cx.stack.box_reg(base, val_reg);
            exec_bytes_set_index(cx, obj, idx, val)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::MapSetIndex => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let idx_reg = hi(w1);
            let val_reg = lo(w1);
            let obj = cx.stack.box_reg(base, first_reg);
            let idx = cx.stack.box_reg(base, idx_reg);
            let val = cx.stack.box_reg(base, val_reg);
            exec_map_set_index(cx, obj, idx, val)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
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
        | OpCode::ObjectRest
        | OpCode::ObjectKeys
        | OpCode::ObjectMerge
        | OpCode::MakeClass
        | OpCode::Inherit
        | OpCode::Method
        | OpCode::DefineStatic
        | OpCode::DefineGetter
        | OpCode::DefineSetter
        | OpCode::DefineStaticGetter
        | OpCode::DefineStaticSetter
        | OpCode::BindMethod
        | OpCode::KindOf
        | OpCode::TypeTest
        | OpCode::In
        | OpCode::IsNull
        | OpCode::IsArray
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
        | OpCode::Await
        | OpCode::Spawn
        | OpCode::Yield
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
        | OpCode::CallNativeOp
        | OpCode::IntrinsicDirect
        | OpCode::LoadNativeGlobalIdx
        | OpCode::BuildMap
        | OpCode::Convert
        | OpCode::BytesLength => {
            exec_build_op(cx, op, code, ip, base, frame_idx, closure, first_reg)
        }
    }
}
