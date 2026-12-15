use super::obj::HeapObj;
use super::structs::HeapInner;
use crate::value::VmValue;
use std::sync::Arc;
use vn_types::value::{EnumVariantData, VariantDef};

pub(crate) struct EnumView<'a> {
    pub(crate) def: &'a Arc<VariantDef>,
    pub(crate) slots: &'a [VmValue],
    pub(crate) class_id: Option<u32>,
}

impl EnumView<'_> {
    pub(crate) fn tag(&self) -> i64 {
        self.def.tag
    }
}

impl HeapInner {
    pub(crate) fn register_variant(&mut self, class_id: u32, def: Arc<VariantDef>) -> VmValue {
        let tag = def.tag as i32;
        self.variants.insert((class_id, tag), def);
        VmValue::from_variant(class_id, tag)
    }

    pub(crate) fn enum_view(&self, value: VmValue) -> Option<EnumView<'_>> {
        if value.is_variant() {
            let class_id = value.variant_class_id();
            let def = self.variants.get(&(class_id, value.variant_tag()))?;
            return Some(EnumView {
                def,
                slots: &[],
                class_id: Some(class_id),
            });
        }
        if !value.is_heap() {
            return None;
        }
        match self.get(value.as_heap())? {
            HeapObj::EnumVariant(data) => Some(EnumView {
                def: &data.def,
                slots: &data.slots,
                class_id: data.enum_class_id,
            }),
            HeapObj::Str(_)
            | HeapObj::Array(_)
            | HeapObj::Tuple(_)
            | HeapObj::Object(_)
            | HeapObj::Buffer(_)
            | HeapObj::Module(_)
            | HeapObj::FrozenModule(_)
            | HeapObj::VmClosure(_)
            | HeapObj::Class(_)
            | HeapObj::NativeFn(..)
            | HeapObj::BoundMethod(_)
            | HeapObj::Map(_)
            | HeapObj::Set(_)
            | HeapObj::Task(_)
            | HeapObj::TaskHandle(_)
            | HeapObj::Range(_)
            | HeapObj::BigInt(_)
            | HeapObj::Decimal(_)
            | HeapObj::Generator(_)
            | HeapObj::Spread(_)
            | HeapObj::Upvalue(_) => None,
        }
    }

    pub(crate) fn variant_value(&mut self, data: EnumVariantData) -> VmValue {
        if data.def.plain {
            let class_id = data
                .enum_class_id
                .expect("a plain enum variant is always made inside its enum class");
            return self.register_variant(class_id, data.def);
        }
        VmValue::from_heap(self.alloc(HeapObj::EnumVariant(Box::new(data))))
    }
}
