use vn_core::OpCode;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::value::VmValue;

use super::super::{hi, lo};

#[inline(always)]
pub(super) fn float_fast(a: VmValue, b: VmValue, heap: &vn_vm::heap::Heap) -> Option<(f64, f64)> {
    if a.is_f64() && b.is_f64() {
        Some((a.as_f64(), b.as_f64()))
    } else if (a.is_f64() || heap.is_int(a)) && (b.is_f64() || heap.is_int(b)) {
        Some((mixed_to_f64(a, heap), mixed_to_f64(b, heap)))
    } else {
        None
    }
}

#[inline(always)]
pub(super) fn mixed_to_f64(v: VmValue, heap: &vn_vm::heap::Heap) -> f64 {
    if v.is_f64() {
        v.as_f64()
    } else {
        heap.to_f64_val(v)
    }
}

pub(crate) fn exec_float_arith(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<()> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (r1, r2) = (hi(w1), lo(w1));
    match op {
        OpCode::AddFloat => {
            if let Some((a_val, b_val)) = cx.stack.float_pair(base, r1, r2) {
                cx.stack
                    .unbox_into_reg(base, first_reg, VmValue::from_f64(a_val + b_val))?;
            } else {
                let a = cx.stack.box_reg(base, r1);
                let b = cx.stack.box_reg(base, r2);
                match float_fast(a, b, &cx.heap) {
                    Some((av, bv)) => {
                        cx.stack
                            .unbox_into_reg(base, first_reg, VmValue::from_f64(av + bv))?;
                    }
                    None => {
                        let r = vn_vm::exec::arith::add(a, b, &mut cx.heap)?;
                        cx.stack.unbox_into_reg(base, first_reg, r)?;
                    }
                };
            }
        }
        OpCode::SubFloat => {
            if let Some((a_val, b_val)) = cx.stack.float_pair(base, r1, r2) {
                cx.stack
                    .unbox_into_reg(base, first_reg, VmValue::from_f64(a_val - b_val))?;
            } else {
                let a = cx.stack.box_reg(base, r1);
                let b = cx.stack.box_reg(base, r2);
                match float_fast(a, b, &cx.heap) {
                    Some((av, bv)) => {
                        cx.stack
                            .unbox_into_reg(base, first_reg, VmValue::from_f64(av - bv))?;
                    }
                    None => {
                        let r = vn_vm::exec::arith::sub(a, b, &mut cx.heap)?;
                        cx.stack.unbox_into_reg(base, first_reg, r)?;
                    }
                };
            }
        }
        OpCode::MulFloat => {
            if let Some((a_val, b_val)) = cx.stack.float_pair(base, r1, r2) {
                cx.stack
                    .unbox_into_reg(base, first_reg, VmValue::from_f64(a_val * b_val))?;
            } else {
                let a = cx.stack.box_reg(base, r1);
                let b = cx.stack.box_reg(base, r2);
                match float_fast(a, b, &cx.heap) {
                    Some((av, bv)) => {
                        cx.stack
                            .unbox_into_reg(base, first_reg, VmValue::from_f64(av * bv))?;
                    }
                    None => {
                        let r = vn_vm::exec::arith::mul(a, b, &mut cx.heap)?;
                        cx.stack.unbox_into_reg(base, first_reg, r)?;
                    }
                };
            }
        }
        OpCode::DivFloat => {
            if let Some((a_val, b_val)) = cx.stack.float_pair(base, r1, r2) {
                cx.stack
                    .unbox_into_reg(base, first_reg, VmValue::from_f64(a_val / b_val))?;
            } else {
                let a = cx.stack.box_reg(base, r1);
                let b = cx.stack.box_reg(base, r2);
                match float_fast(a, b, &cx.heap) {
                    Some((av, bv)) => {
                        cx.stack
                            .unbox_into_reg(base, first_reg, VmValue::from_f64(av / bv))?;
                    }
                    None => {
                        let r = vn_vm::exec::arith::div(a, b, &mut cx.heap)?;
                        cx.stack.unbox_into_reg(base, first_reg, r)?;
                    }
                };
            }
        }
        OpCode::ModFloat => {
            if let Some((a_val, b_val)) = cx.stack.float_pair(base, r1, r2) {
                cx.stack
                    .unbox_into_reg(base, first_reg, VmValue::from_f64(a_val % b_val))?;
            } else {
                let a = cx.stack.box_reg(base, r1);
                let b = cx.stack.box_reg(base, r2);
                match float_fast(a, b, &cx.heap) {
                    Some((av, bv)) => {
                        cx.stack
                            .unbox_into_reg(base, first_reg, VmValue::from_f64(av % bv))?;
                    }
                    None => {
                        let r = vn_vm::exec::arith::modulo(a, b, &mut cx.heap)?;
                        cx.stack.unbox_into_reg(base, first_reg, r)?;
                    }
                };
            }
        }
        OpCode::PowFloat => {
            if let Some((a_val, b_val)) = cx.stack.float_pair(base, r1, r2) {
                cx.stack.unbox_into_reg(
                    base,
                    first_reg,
                    VmValue::from_f64(vn_core::pow_float(a_val, b_val)),
                )?;
            } else {
                let a = cx.stack.box_reg(base, r1);
                let b = cx.stack.box_reg(base, r2);
                match float_fast(a, b, &cx.heap) {
                    Some((av, bv)) => {
                        cx.stack.unbox_into_reg(
                            base,
                            first_reg,
                            VmValue::from_f64(vn_core::pow_float(av, bv)),
                        )?;
                    }
                    None => {
                        let r = vn_vm::exec::arith::pow(a, b, &mut cx.heap)?;
                        cx.stack.unbox_into_reg(base, first_reg, r)?;
                    }
                };
            }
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
        | OpCode::BytesLength => {
            return Err(vn_vm::error::RuntimeError::new(
                "mismatched opcode dispatcher: BytesLength",
            ));
        }
    }
    Ok(())
}
