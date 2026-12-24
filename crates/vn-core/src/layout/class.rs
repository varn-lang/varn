use super::{GcLayout, GcSlot, TypeLayout};
use crate::FieldKind;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FieldLayout {
    pub name: Arc<str>,

    pub kind: Option<FieldKind>,

    pub offset: u32,
    pub layout: TypeLayout,

    #[serde(default = "published")]
    pub public: bool,
}

fn published() -> bool {
    true
}

impl FieldLayout {
    pub fn at(offset: u32, kind: Option<FieldKind>) -> Self {
        Self {
            name: Arc::from(""),
            kind,
            offset,
            layout: TypeLayout::of_field(kind),
            public: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ClassLayout {
    pub payload_size: u32,

    pub alignment: u32,

    pub fields: Vec<FieldLayout>,

    pub gc: GcLayout,

    pub method_slots: Vec<Arc<str>>,

    #[serde(default)]
    pub members: Vec<super::MemberEntry>,

    #[serde(default)]
    pub static_members: Vec<super::MemberEntry>,

    #[serde(default)]
    pub is_value: bool,

    #[serde(default)]
    pub implements: Vec<Arc<str>>,

    #[serde(default)]
    pub type_variance: Vec<crate::Variance>,
}

impl ClassLayout {
    pub fn from_fields(fields_in: &[(Arc<str>, Option<FieldKind>)]) -> Self {
        let mut fields = Vec::with_capacity(fields_in.len());
        let mut cur_offset = 0u32;
        let mut max_align = 8u32;
        let mut gc = GcLayout::default();

        for (field_name, kind) in fields_in {
            let layout = TypeLayout::of_field(*kind);
            let align = layout.align;
            max_align = max_align.max(align);
            let padding = (align - (cur_offset % align)) % align;
            cur_offset += padding;

            let offset = cur_offset;
            if layout.repr.holds_reference() {
                gc.slots.push(GcSlot {
                    offset,
                    repr: layout.repr,
                });
            }
            cur_offset += layout.size;
            fields.push(FieldLayout {
                name: field_name.clone(),
                kind: *kind,
                offset,
                layout,
                public: true,
            });
        }

        let end_padding = (max_align - (cur_offset % max_align)) % max_align;
        let payload_size = cur_offset + end_padding;

        Self {
            payload_size,
            alignment: max_align,
            fields,
            gc,
            method_slots: Vec::new(),
            members: Vec::new(),
            static_members: Vec::new(),
            is_value: false,
            implements: Vec::new(),
            type_variance: Vec::new(),
        }
    }

    pub fn hide_fields(&mut self, hidden: &[Arc<str>]) {
        for field in &mut self.fields {
            if hidden.contains(&field.name) {
                field.public = false;
            }
        }
    }

    pub fn member(&self, selector: u32) -> Option<super::MemberSlot> {
        self.members
            .binary_search_by_key(&selector, |entry| entry.selector)
            .ok()
            .map(|at| self.members[at].slot)
    }

    pub fn static_member(&self, selector: u32) -> Option<super::MemberSlot> {
        self.static_members
            .binary_search_by_key(&selector, |entry| entry.selector)
            .ok()
            .map(|at| self.static_members[at].slot)
    }

    pub fn get_field(&self, name: &str) -> Option<&FieldLayout> {
        self.fields.iter().find(|f| f.name.as_ref() == name)
    }

    pub fn field_slot(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.name.as_ref() == name)
    }

    pub fn get_field_by_index(&self, idx: usize) -> Option<&FieldLayout> {
        self.fields.get(idx)
    }

    pub fn field_count(&self) -> usize {
        self.fields.len()
    }
}
