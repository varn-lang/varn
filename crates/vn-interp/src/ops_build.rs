use super::ops_objects_collections::ObjectFlow;
use super::{hi, lo};
use vn_core::OpCode;
use vn_vm::closure::VmClosure;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::value::VmValue;

#[inline(always)]
pub(crate) fn exec_build_op(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<Option<ObjectFlow>> {
    let _ = (frame_idx, closure);
    match op {
        OpCode::BuildArray | OpCode::BuildTuple => {
            let is_tuple = op == OpCode::BuildTuple;
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let w2 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let (dest, start_reg) = (hi(w1), lo(w1));
            let count = hi(w2);
            let mut elems = Vec::with_capacity(count);
            for i in 0..count {
                let nv = cx.stack.box_reg(base, start_reg + i);
                elems.push(nv);
            }
            let built = if is_tuple {
                cx.heap.alloc_tuple_vm(elems)
            } else {
                let storage = vn_core::ArrayStorage::from_bits(lo(w2) as u8)
                    .unwrap_or(vn_core::ArrayStorage::Boxed);
                cx.heap.alloc_array_slice_vm(storage, &elems)
            };
            cx.stack.unbox_into_reg(base, dest, built)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::BuildMap => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let w2 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let (dest, start_reg) = (hi(w1), lo(w1));
            let count = hi(w2);
            let map = cx.heap.alloc_map_sized(count);
            for i in 0..count {
                let k_nv = cx.stack.box_reg(base, start_reg + i * 2);
                let v_nv = cx.stack.box_reg(base, start_reg + i * 2 + 1);
                let key = cx.heap.canonical_map_key(k_nv);
                cx.heap.map_put(map, key, v_nv);
            }
            cx.stack.unbox_into_reg(base, dest, map)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::BuildObject => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let (dest, count) = (hi(w1), lo(w1));
            let obj_nv = cx.heap.alloc_object();
            for _ in 0..count {
                let k_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
                *ip += 1;
                let w = vn_vm::exec::fetch::peek_word(code, *ip);
                *ip += 1;
                let val_reg = hi(w);
                let key_nv = closure.constants[k_idx];
                let key = cx
                    .heap
                    .str_val(key_nv)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| {
                        closure.proto.chunk.constants[k_idx]
                            .as_str()
                            .unwrap_or("")
                            .to_string()
                    });
                let val = cx.stack.box_reg(base, val_reg);
                vn_vm::exec::props::set_property(obj_nv, &key, val, &mut cx.heap)?;
            }
            cx.stack.unbox_into_reg(base, dest, obj_nv)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::BuildObjectWithShape => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let shape_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            let (dest, start_reg) = (hi(w1), lo(w1));
            let shape = closure
                .proto
                .resolved_shape(shape_idx)
                .expect("invalid shape");
            let count = shape.property_names.len();
            let boxed: Vec<VmValue> = cx.stack.box_range(base, start_reg, count);
            cx.stack.unbox_into_reg(
                base,
                dest,
                cx.heap.alloc_object_with_shape_slice(&shape, &boxed),
            )?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::ObjectRest => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let w2 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let (dest, src) = (hi(w1), lo(w1));
            let skip_count = hi(w2);
            let mut skip_keys = Vec::with_capacity(skip_count);
            for _ in 0..skip_count {
                let k_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
                *ip += 1;
                let key_nv = closure.constants[k_idx];
                skip_keys.push(cx.heap.str_val(key_nv).unwrap_or_else(|| {
                    closure.proto.chunk.constants[k_idx]
                        .as_str()
                        .unwrap_or("")
                        .into()
                }));
            }
            let obj = cx.stack.box_reg(base, src);
            let r = cx.exec_object_rest(obj, &skip_keys)?;
            cx.stack.unbox_into_reg(base, dest, r)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::ObjectKeys => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let obj = cx.stack.box_reg(base, src);
            let r = cx.exec_object_keys(obj)?;
            cx.stack.unbox_into_reg(base, first_reg, r)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::ObjectMerge => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let dest_nv = cx.stack.box_reg(base, first_reg);
            let src_nv = cx.stack.box_reg(base, src);
            cx.stack.unbox_into_reg(
                base,
                first_reg,
                vn_vm::exec::collections::object_merge(dest_nv, src_nv, &mut cx.heap)?,
            )?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::WrapSpread => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let v = cx.stack.box_reg(base, src);
            let spread = cx.heap.alloc_spread(v);
            cx.stack.unbox_into_reg(base, first_reg, spread)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::ArrayLength => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let arr = cx.stack.box_reg(base, src);
            let r = cx.exec_array_length(arr)?;
            cx.stack.unbox_into_reg(base, first_reg, r)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::BytesLength => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let v = cx.stack.box_reg(base, src);
            let r = cx.exec_bytes_length(v)?;
            cx.stack.unbox_into_reg(base, first_reg, r)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::ArrayPush => {
            let val_reg = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let arr = cx.stack.box_reg(base, first_reg);
            let val = cx.stack.box_reg(base, val_reg);
            cx.exec_array_push(arr, val)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::ArrayPop => {
            let arr_reg = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let arr = cx.stack.box_reg(base, arr_reg);
            let r = cx.exec_array_pop(arr)?;
            cx.stack.unbox_into_reg(base, first_reg, r)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::ArrayExtend => {
            let src_reg = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let arr = cx.stack.box_reg(base, first_reg);
            let src = cx.stack.box_reg(base, src_reg);
            cx.exec_array_extend(arr, src)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::In => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let (src1, src2) = (hi(w1), lo(w1));
            let a = cx.stack.box_reg(base, src1);
            let b = cx.stack.box_reg(base, src2);
            let r = vn_vm::exec::advanced::op_in(a, b, &cx.heap);
            cx.stack
                .unbox_into_reg(base, first_reg, VmValue::from_bool(r))?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::TypeTest => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let (src1, src2) = (hi(w1), lo(w1));
            let a = cx.stack.box_reg(base, src1);
            let b = cx.stack.box_reg(base, src2);
            let r = vn_vm::exec::advanced::type_test(a, b, &cx.heap);
            cx.stack
                .unbox_into_reg(base, first_reg, VmValue::from_bool(r))?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::KindOf => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let v = cx.stack.box_reg(base, src);
            let s = cx.exec_kind_of(v);
            cx.stack
                .unbox_into_reg(base, first_reg, cx.heap.alloc_str(s))?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::IsNull => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let v = cx.stack.box_reg(base, src);
            let res = VmValue::from_bool(v.is_null());
            cx.stack.unbox_into_reg(base, first_reg, res)?;
            Ok(Some(ObjectFlow::ContinueInstruction))
        }
        OpCode::IsArray => {
            let src = hi(vn_vm::exec::fetch::peek_word(code, *ip));
            *ip += 1;
            let v = cx.stack.box_reg(base, src);
            let is_arr = if v.is_heap() {
                matches!(
                    cx.heap.get(v.as_heap()),
                    Some(vn_vm::heap::HeapObj::Array(_))
                )
            } else {
                false
            };
            cx.stack
                .unbox_into_reg(base, first_reg, VmValue::from_bool(is_arr))?;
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
        | OpCode::IfaceGet
        | OpCode::IfaceSet
        | OpCode::IfaceInvoke
        | OpCode::SuperInvokeSlot
        | OpCode::CallSpread
        | OpCode::Return
        | OpCode::GetIndex
        | OpCode::SetIndex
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
        | OpCode::AssertNotNull
        | OpCode::StrConcat
        | OpCode::StrLength
        | OpCode::StrSlice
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
        | OpCode::MapGetIndex
        | OpCode::MapSetIndex
        | OpCode::Convert => Ok(None),
    }
}
