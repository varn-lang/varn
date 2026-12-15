use super::obj::HeapObj;
use super::structs::HeapInner;
use crate::value::VmValue;
use std::sync::Arc;
use vn_types::value::{EnumVariantData, VariantDef};

pub(crate) struct VariantEntry {
    pub(crate) def: Arc<VariantDef>,
    pub(crate) class_id: Option<u32>,
}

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
    pub(crate) fn intern_variant(
        &mut self,
        def: Arc<VariantDef>,
        class_id: Option<u32>,
    ) -> VmValue {
        let key = Arc::as_ptr(&def) as usize;
        if let Some(class_id) = class_id
            && let Some(&id) = self.variant_by_class.get(&(class_id, def.tag))
        {
            self.variant_ids.insert(key, id);
            return VmValue::from_variant(id);
        }
        if let Some(&id) = self.variant_ids.get(&key) {
            if let Some(class_id) = class_id {
                self.bind_variant_class(VmValue::from_variant(id), class_id);
            }
            return VmValue::from_variant(id);
        }
        let tag = def.tag;
        self.variants.push(VariantEntry { def, class_id });
        let id = self.variants.len() as u32;
        self.variant_ids.insert(key, id);
        if let Some(class_id) = class_id {
            self.variant_by_class.entry((class_id, tag)).or_insert(id);
        }
        VmValue::from_variant(id)
    }

    pub(crate) fn bind_variant_class(&mut self, value: VmValue, class_id: u32) {
        if value.is_variant()
            && let Some(entry) = (value.variant_id() as usize)
                .checked_sub(1)
                .and_then(|at| self.variants.get_mut(at))
        {
            entry.class_id = Some(class_id);
            self.variant_by_class
                .entry((class_id, entry.def.tag))
                .or_insert(value.variant_id());
        }
    }

    pub(crate) fn enum_view(&self, value: VmValue) -> Option<EnumView<'_>> {
        if value.is_variant() {
            let entry = self
                .variants
                .get((value.variant_id() as usize).checked_sub(1)?)?;
            return Some(EnumView {
                def: &entry.def,
                slots: &[],
                class_id: entry.class_id,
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
            return self.intern_variant(data.def, data.enum_class_id);
        }
        VmValue::from_heap(self.alloc(HeapObj::EnumVariant(Box::new(data))))
    }
}
