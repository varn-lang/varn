use super::str::HeapStr;
use super::text_keys::TextKey;
use crate::closure::VmClosure;
use crate::value::VmValue;
use std::rc::Rc;
use std::sync::Arc;
use vn_types::{
    value::{BoundMethod, FrozenModuleObj, MapRef, ModuleObj, ObjRef, RangeData, SetRef},
    ClassObj, NativeFn, VmArray,
};

#[derive(Debug)]
#[repr(u8)]
pub enum HeapObj {
    Str(TextKey, HeapStr) = vn_types::cell::CELL_KIND_TEXT,
    Array(VmArray) = vn_types::cell::CELL_KIND_ARRAY,
    Tuple(VmArray),
    Object(ObjRef),
    Buffer(vn_types::VmBuffer) = vn_types::cell::CELL_KIND_BYTES,

    Module(Rc<ModuleObj>),

    FrozenModule(Arc<FrozenModuleObj>),
    VmClosure(Rc<VmClosure>),
    Class(Rc<ClassObj>),
    NativeFn(NativeFn, &'static str, u64),
    BoundMethod(Box<BoundMethod>),
    Map(MapRef) = vn_types::cell::CELL_KIND_MAP,
    Set(SetRef) = vn_types::cell::CELL_KIND_SET,
    Task(crate::task::TaskStart),
    TaskHandle(Rc<crate::task::TaskCell>),
    Range(RangeData),
    BigInt(Box<num_bigint::BigInt>) = vn_types::cell::CELL_KIND_BIGINT,
    Decimal(Box<bigdecimal::BigDecimal>) = vn_types::cell::CELL_KIND_DECIMAL,
    Generator(Rc<crate::generator::GenState>),
    Spread(VmValue),
    Upvalue(crate::closure::UpvalueCell),
}

impl HeapObj {
    #[inline(always)]
    pub(crate) fn text_to_change(&mut self) -> Option<&mut HeapStr> {
        if let HeapObj::Str(key, text) = self {
            key.forget();
            return Some(text);
        }
        None
    }

    pub(crate) fn header_bits(&self) -> u8 {
        use vn_types::cell::{STATE_NEEDS_DROP, STATE_SIDE_TABLE};
        match self {
            HeapObj::Class(_)
            | HeapObj::Generator(_)
            | HeapObj::VmClosure(_)
            | HeapObj::Str(..) => STATE_NEEDS_DROP | STATE_SIDE_TABLE,
            HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::Array(_)
            | HeapObj::Tuple(_)
            | HeapObj::Buffer(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::BoundMethod(_)
            | HeapObj::Map(_)
            | HeapObj::Set(_)
            | HeapObj::Task(_)
            | HeapObj::TaskHandle(_)
            | HeapObj::Range(_) => STATE_NEEDS_DROP,
            HeapObj::Object(_)
            | HeapObj::NativeFn(..)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_) => 0,
        }
    }

    #[inline(always)]
    pub(crate) fn may_hold_references(&self) -> bool {
        match self {
            HeapObj::Str(..)
            | HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::Range(_)
            | HeapObj::NativeFn(..)
            | HeapObj::FrozenModule(_)
            | HeapObj::Buffer(_) => false,
            HeapObj::Module(_)
            | HeapObj::Array(_)
            | HeapObj::Tuple(_)
            | HeapObj::Object(_)
            | HeapObj::VmClosure(_)
            | HeapObj::Class(_)
            | HeapObj::Map(_)
            | HeapObj::Set(_)
            | HeapObj::BoundMethod(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_)
            | HeapObj::Task(_)
            | HeapObj::TaskHandle(_)
            | HeapObj::Generator(_) => true,
        }
    }

    pub(crate) fn tag(&self) -> vn_core::RuntimeKind {
        use vn_core::RuntimeKind;
        match self {
            HeapObj::Str(..) => RuntimeKind::Str,
            HeapObj::Array(_) => RuntimeKind::Array,
            HeapObj::Tuple(_) => RuntimeKind::Tuple,
            HeapObj::Object(_) | HeapObj::Module(_) | HeapObj::FrozenModule(_) => {
                RuntimeKind::Object
            }
            HeapObj::VmClosure(_) | HeapObj::NativeFn(..) | HeapObj::BoundMethod(_) => {
                RuntimeKind::Function
            }
            HeapObj::Class(_) => RuntimeKind::Class,
            HeapObj::Map(_) => RuntimeKind::Map,
            HeapObj::Set(_) => RuntimeKind::Set,
            HeapObj::Task(_) => RuntimeKind::Task,
            HeapObj::TaskHandle(_) => RuntimeKind::TaskHandle,
            HeapObj::Range(_) => RuntimeKind::Range,
            HeapObj::BigInt(_) => RuntimeKind::BigInt,
            HeapObj::Decimal(_) => RuntimeKind::Decimal,
            HeapObj::Generator(g) if g.is_async => RuntimeKind::AsyncGeneratorCursor,
            HeapObj::Generator(_) => RuntimeKind::GeneratorCursor,
            HeapObj::Spread(_) => RuntimeKind::Array,
            HeapObj::Upvalue(_) => RuntimeKind::Opaque,
            HeapObj::Buffer(_) => RuntimeKind::Bytes,
        }
    }
}
