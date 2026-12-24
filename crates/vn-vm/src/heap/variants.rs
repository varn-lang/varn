use super::cells::SlotState;
use super::structs::HeapInner;
use crate::value::VmValue;
use vn_types::value::VariantDef;

pub(crate) struct EnumView<'a> {
    pub(crate) def: &'static VariantDef,
    pub(crate) slots: &'a [VmValue],
    pub(crate) class_id: u32,
}

impl EnumView<'_> {
    pub(crate) fn tag(&self) -> i64 {
        self.def.tag
    }
}

impl HeapInner {
    #[inline]
    pub(crate) fn enum_view(&self, value: VmValue) -> Option<EnumView<'_>> {
        if value.is_variant() {
            let class_id = value.variant_class_id();
            let def = self.variants.get(&(class_id, value.variant_tag()))?;
            return Some(EnumView {
                def,
                slots: &[],
                class_id,
            });
        }
        let variant = unsafe { self.variant_of(value)?.as_ref() };
        Some(EnumView {
            def: variant.def,
            slots: variant.slots(),
            class_id: variant.class_id,
        })
    }

    pub(crate) fn define_variant(
        &mut self,
        class_id: u32,
        def: &VariantDef,
        slots: &[VmValue],
    ) -> VmValue {
        let def = def.interned();
        if def.plain {
            let tag = def.tag as i32;
            self.variants.insert((class_id, tag), def);
            return VmValue::from_variant(class_id, tag);
        }
        self.alloc_variant(def, class_id, slots.iter().copied())
    }

    pub(crate) fn alloc_variant(
        &mut self,
        def: &'static VariantDef,
        class_id: u32,
        slots: impl Iterator<Item = VmValue>,
    ) -> VmValue {
        if let Some(h) = &self.hotspot {
            h.borrow_mut()
                .record_alloc(vn_core::RuntimeKind::Enum.name());
        }
        let r = self
            .cells
            .alloc_variant(def, class_id, slots, SlotState::Young);
        self.young.born.push(r);
        VmValue::from_heap(r)
    }

    pub(crate) fn variant_from(
        &mut self,
        template: VmValue,
        payload: &[VmValue],
    ) -> Option<VmValue> {
        let Some(model) = self.variant_of(template) else {
            return template.is_variant().then_some(template);
        };
        let def = model.def;
        if def.fields.is_empty() {
            return Some(template);
        }
        let shared = model.slots()[..def.shared].iter().copied();
        let own = (0..def.fields.len() - def.shared)
            .map(|at| payload.get(at).copied().unwrap_or(VmValue::null()));
        Some(self.alloc_variant(def, model.class_id, shared.chain(own)))
    }
}
