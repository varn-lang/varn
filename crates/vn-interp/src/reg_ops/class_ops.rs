use vn_core::OpCode;
use vn_vm::closure::VmClosure;
use vn_vm::error::{RuntimeError, VmResult};
use vn_vm::exec::ctx::ExecCtx;

pub(crate) fn exec_class_op(
    cx: &mut ExecCtx,
    op: OpCode,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
    first_reg: usize,
) -> VmResult<()> {
    match op {
        OpCode::MakeClass => {
            let super_reg = (vn_vm::exec::fetch::peek_word(code, *ip) >> 8) as usize;
            *ip += 1;
            let name_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            let dest = first_reg;
            let name_nv = closure.constants[name_idx];
            let name = cx
                .heap
                .str_val(name_nv)
                .ok_or_else(|| RuntimeError::new("MakeClass: non-string const"))?;
            let cls =
                vn_vm::exec::class::op_class(&closure.proto.chunk.source_file, &name, &mut cx.heap);
            cx.stack.unbox_into_reg(base, dest, cls)?;
            if super_reg != 0 {
                let super_nv = cx.stack.box_reg(base, super_reg);
                vn_vm::exec::class::op_inherit(cls, super_nv, &mut cx.heap)?;
            }
        }
        OpCode::Inherit => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let (class_reg, super_reg) = ((w1 >> 8) as usize, (w1 & 0xFF) as usize);
            let class_nv = cx.stack.box_reg(base, class_reg);
            let super_nv = cx.stack.box_reg(base, super_reg);
            vn_vm::exec::class::op_inherit(class_nv, super_nv, &mut cx.heap)?;
        }
        OpCode::Method
        | OpCode::DefineStatic
        | OpCode::DefineGetter
        | OpCode::DefineSetter
        | OpCode::DefineStaticGetter
        | OpCode::DefineStaticSetter => {
            let def = vn_core::MemberDef::of_opcode(op)
                .ok_or_else(|| RuntimeError::new("member definition: unknown opcode"))?;
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let key_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
            *ip += 1;
            let (class_reg, fn_reg) = ((w1 >> 8) as usize, (w1 & 0xFF) as usize);
            let class_nv = cx.stack.box_reg(base, class_reg);
            let fn_nv = cx.stack.box_reg(base, fn_reg);
            let key_nv = closure.constants[key_idx];
            let key = cx.heap.str_val(key_nv).ok_or_else(|| {
                RuntimeError::new(format!("define {}: non-string const", def.label()))
            })?;
            vn_vm::exec::class::op_define_member(class_nv, &key, fn_nv, def, &mut cx.heap)?;
        }
        OpCode::BindMethod => {
            let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
            *ip += 1;
            let (receiver_reg, function_reg) = ((w1 >> 8) as usize, (w1 & 0xFF) as usize);
            let receiver = cx.stack.box_reg(base, receiver_reg);
            let function = cx.stack.box_reg(base, function_reg);
            let bound =
                vn_vm::exec::props::bind_method_to_receiver(&mut cx.heap, receiver, function, None);
            cx.stack.unbox_into_reg(base, first_reg, bound)?;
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
        | OpCode::DeclareLayout
        | OpCode::FreezeClass
        | OpCode::AllocInstance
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

#[inline]
pub(crate) fn exec_new_variant_reg(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
) -> VmResult<()> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let w2 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let (dest, start) = ((w1 >> 8) as usize, (w1 & 0xFF) as usize);
    let (count, template) = ((w2 >> 8) as usize, (w2 & 0xFF) as usize);
    let built = cx.new_variant_from_regs(base, template, start, count)?;
    cx.stack.unbox_into_reg(base, dest, built)
}

pub(crate) fn exec_make_enum_variant_reg(
    cx: &mut ExecCtx,
    code: &[u16],
    ip: &mut usize,
    base: usize,
    frame_idx: usize,
    closure: &VmClosure,
) -> VmResult<()> {
    let w1 = vn_vm::exec::fetch::peek_word(code, *ip);
    *ip += 1;
    let def_idx = vn_vm::exec::fetch::peek_word(code, *ip) as usize;
    *ip += 1;
    let dest = (w1 >> 8) as usize;
    let class_nv = cx.stack.box_reg(base, (w1 & 0xFF) as usize);
    let iv = cx.make_enum_variant(&closure.proto.chunk.constants, def_idx, class_nv)?;
    cx.stack.unbox_into_reg(base, dest, iv)?;
    cx.frames[frame_idx].ip = *ip;
    Ok(())
}
