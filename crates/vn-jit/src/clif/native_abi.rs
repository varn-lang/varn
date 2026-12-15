use cranelift_codegen::ir::{types, AbiParam, Signature};
use cranelift_codegen::isa::CallConv;
use vn_types::register_meta::SlotKind;

pub(crate) use vn_jit_image::NativeShape;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NativeClass {
    Word,
    Float,
    Boxed,
}

impl NativeClass {
    pub(crate) fn of(kind: SlotKind) -> Self {
        match kind {
            SlotKind::Int | SlotKind::U64 | SlotKind::Bool | SlotKind::Char | SlotKind::Variant => {
                NativeClass::Word
            }
            SlotKind::Float | SlotKind::F32 => NativeClass::Float,
            SlotKind::Str | SlotKind::Ref | SlotKind::Dynamic => NativeClass::Boxed,
        }
    }

    fn push(self, params: &mut Vec<AbiParam>) {
        match self {
            NativeClass::Word => params.push(AbiParam::new(types::I64)),
            NativeClass::Float => params.push(AbiParam::new(types::F64)),
            NativeClass::Boxed => {
                params.push(AbiParam::new(types::I64));
                params.push(AbiParam::new(types::I64));
            }
        }
    }

    pub(crate) fn words(self) -> usize {
        match self {
            NativeClass::Word | NativeClass::Float => 1,
            NativeClass::Boxed => 2,
        }
    }
}

pub(crate) const CALL_CONV: CallConv = CallConv::Tail;

pub(crate) trait ShapeSignatures {
    fn self_signature(&self) -> Signature;
    fn signature(&self) -> Signature;
}

impl ShapeSignatures for NativeShape {
    fn self_signature(&self) -> Signature {
        let mut sig = Signature::new(CALL_CONV);
        for _ in 0..2 {
            sig.params.push(AbiParam::new(types::I64));
        }
        for c in &self.params[1..] {
            NativeClass::of(*c).push(&mut sig.params);
        }
        NativeClass::of(self.ret).push(&mut sig.returns);
        sig
    }

    fn signature(&self) -> Signature {
        let mut sig = Signature::new(CALL_CONV);
        sig.params.push(AbiParam::new(types::I64));
        sig.params.push(AbiParam::new(types::I64));
        for c in &self.params {
            NativeClass::of(*c).push(&mut sig.params);
        }
        NativeClass::of(self.ret).push(&mut sig.returns);
        sig
    }
}
