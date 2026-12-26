use super::super::{hi, lo};
use super::int_overflow;
use vn_core::OpCode;
use vn_vm::error::VmResult;
use vn_vm::exec::ctx::ExecCtx;
use vn_vm::value::VmValue;

macro_rules! imm_compare {
    ($ctx:ident, $base:ident, $src:ident, $dest:ident, $imm:ident, $int_cmp:tt, $heap_cmp:path) => {{
        let verdict = if $ctx.stack.reg_class($base, $src) == vn_vm::frame_store::SlotClass::Gpr {
            $ctx.stack.g($base, $src) $int_cmp $imm
        } else {
            let v = $ctx.stack.box_reg($base, $src);
            if $ctx.heap.is_int(v) {
                $ctx.heap.as_int(v) $int_cmp $imm
            } else {
                $heap_cmp(v, VmValue::from_int($imm), &$ctx.heap)
            }
        };
        $ctx.stack
            .unbox_into_reg($base, $dest, VmValue::from_bool(verdict))?;
    }};
}

pub(crate) fn exec_imm(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    first_reg: usize,
) -> VmResult<()> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let src = hi(w1);
    let imm = lo(w1) as i8 as i64;
    match op {
        OpCode::AddImm => {
            if cx.stack.reg_class(base, src) == vn_vm::frame_store::SlotClass::Gpr {
                let a_val = cx.stack.g(base, src);
                match vn_core::add_int(a_val, imm) {
                    Some(r) => cx
                        .stack
                        .unbox_into_reg(base, first_reg, VmValue::from_int(r))?,
                    None => return Err(int_overflow("+", a_val, imm)),
                }
            } else {
                let v = cx.stack.box_reg(base, src);
                if cx.heap.is_int(v) {
                    let a_val = cx.heap.as_int(v);
                    match vn_core::add_int(a_val, imm) {
                        Some(r) => {
                            cx.stack
                                .unbox_into_reg(base, first_reg, VmValue::from_int(r))?
                        }
                        None => return Err(int_overflow("+", a_val, imm)),
                    };
                } else {
                    let imm_v = VmValue::from_int(imm);
                    let r = vn_vm::exec::arith::add(v, imm_v, &mut cx.heap)?;
                    cx.stack.unbox_into_reg(base, first_reg, r)?;
                }
            }
        }
        OpCode::SubImm => {
            if cx.stack.reg_class(base, src) == vn_vm::frame_store::SlotClass::Gpr {
                let a_val = cx.stack.g(base, src);
                match vn_core::sub_int(a_val, imm) {
                    Some(r) => cx
                        .stack
                        .unbox_into_reg(base, first_reg, VmValue::from_int(r))?,
                    None => return Err(int_overflow("-", a_val, imm)),
                }
            } else {
                let v = cx.stack.box_reg(base, src);
                if cx.heap.is_int(v) {
                    let a_val = cx.heap.as_int(v);
                    match vn_core::sub_int(a_val, imm) {
                        Some(r) => {
                            cx.stack
                                .unbox_into_reg(base, first_reg, VmValue::from_int(r))?
                        }
                        None => return Err(int_overflow("-", a_val, imm)),
                    };
                } else {
                    let imm_v = VmValue::from_int(imm);
                    let r = vn_vm::exec::arith::sub(v, imm_v, &mut cx.heap)?;
                    cx.stack.unbox_into_reg(base, first_reg, r)?;
                }
            }
        }
        OpCode::LtImm => {
            imm_compare!(cx, base, src, first_reg, imm, <, vn_vm::exec::compare::lt_heap)
        }
        OpCode::LteImm => {
            imm_compare!(cx, base, src, first_reg, imm, <=, vn_vm::exec::compare::lte_heap)
        }
        OpCode::GtImm => {
            imm_compare!(cx, base, src, first_reg, imm, >, vn_vm::exec::compare::gt_heap)
        }
        OpCode::GteImm => {
            imm_compare!(cx, base, src, first_reg, imm, >=, vn_vm::exec::compare::gte_heap)
        }
        OpCode::EqImm => {
            imm_compare!(cx, base, src, first_reg, imm, ==, vn_vm::exec::compare::eq)
        }
        OpCode::NeqImm => {
            imm_compare!(cx, base, src, first_reg, imm, !=, vn_vm::exec::compare::neq)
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
        | OpCode::BytesLength => {
            return Err(vn_vm::error::RuntimeError::new(
                "mismatched opcode dispatcher: BytesLength",
            ));
        }
    }
    Ok(())
}
