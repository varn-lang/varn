use crate::ty::{BackendTy, ClassId, SigId, TyTable};
use std::sync::Arc;
use vn_core::layout::ClassLayout;

#[derive(Debug, Clone, PartialEq)]
pub struct FieldInfo {
    pub name: Arc<str>,
    pub ty: BackendTy,

    pub slot: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StaticInfo {
    pub name: Arc<str>,
    pub ty: BackendTy,

    pub sig: Option<crate::ty::SigId>,

    pub slot: u16,
    pub takes_type_args: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VtableEntry {
    pub name: Arc<str>,
    pub sig: SigId,
    pub takes_type_args: bool,
}

#[derive(Debug, Clone)]
pub struct ClassInfo {
    pub name: Arc<str>,
    pub parent: Option<ClassId>,
    pub parent_args: Vec<BackendTy>,
    pub fields: Vec<FieldInfo>,
    pub statics: Vec<StaticInfo>,
    pub vtable: Vec<VtableEntry>,
    pub layout: ClassLayout,

    pub constructor: Option<SigId>,

    pub import_binding: Option<Arc<str>>,
}

pub enum Ancestry<'a> {
    Root,
    Local(ClassId, &'a ClassInfo),
    Foreign(Vec<(Arc<str>, BackendTy)>),
}

impl ClassInfo {
    pub fn new(
        name: Arc<str>,
        parent: Ancestry<'_>,
        fields: Vec<(Arc<str>, BackendTy)>,
        types: &TyTable,
    ) -> Self {
        Self::new_with_methods(name, parent, fields, Vec::new(), Vec::new(), types)
    }

    pub fn new_with_methods(
        name: Arc<str>,
        parent: Ancestry<'_>,
        fields: Vec<(Arc<str>, BackendTy)>,
        methods: Vec<VtableEntry>,
        statics: Vec<StaticInfo>,
        types: &TyTable,
    ) -> Self {
        let (parent_id, parent_info, foreign) = match parent {
            Ancestry::Root => (None, None, Vec::new()),
            Ancestry::Local(id, info) => (Some(id), Some(info), Vec::new()),
            Ancestry::Foreign(prefix) => (None, None, prefix),
        };

        let mut out: Vec<FieldInfo> = parent_info.map(|p| p.fields.clone()).unwrap_or_default();
        for (slot, (fname, fty)) in (out.len() as u16..).zip(foreign) {
            out.push(FieldInfo {
                name: fname,
                ty: fty,
                slot,
            });
        }
        let first_slot = out.len() as u16;
        for (slot, (fname, fty)) in (first_slot..).zip(fields) {
            out.push(FieldInfo {
                name: fname,
                ty: fty,
                slot,
            });
        }
        let kinds: Vec<(Arc<str>, Option<vn_core::FieldKind>)> = out
            .iter()
            .map(|f| (f.name.clone(), f.ty.field_kind(types)))
            .collect();
        let mut layout = ClassLayout::from_fields(&kinds);
        if let Some(parent) = parent_info {
            let inherited: Vec<Arc<str>> = parent
                .layout
                .fields
                .iter()
                .filter(|f| !f.public)
                .map(|f| f.name.clone())
                .collect();
            layout.hide_fields(&inherited);
        }

        let mut vtable: Vec<VtableEntry> =
            parent_info.map(|p| p.vtable.clone()).unwrap_or_default();
        for method in methods {
            if let Some(entry) = vtable.iter_mut().find(|e| e.name == method.name) {
                *entry = method;
            } else {
                vtable.push(method);
            }
        }

        layout.method_slots = vtable.iter().map(|entry| entry.name.clone()).collect();
        let statics: Vec<StaticInfo> = (0u16..)
            .zip(statics)
            .map(|(slot, info)| StaticInfo { slot, ..info })
            .collect();
        let collision = |(a, b): (Arc<str>, Arc<str>)| -> ! {
            panic!("member selectors of `{a}` and `{b}` collide in class `{name}`")
        };
        layout.members = vn_core::layout::member_table(
            out.iter()
                .map(|f| (f.name.clone(), f.slot, vn_core::layout::MemberSource::Field))
                .chain((0u16..).zip(&vtable).map(|(slot, entry)| {
                    (
                        entry.name.clone(),
                        slot,
                        vn_core::layout::MemberSource::Method,
                    )
                })),
        )
        .unwrap_or_else(|pair| collision(pair));
        layout.static_members = vn_core::layout::member_table(
            statics
                .iter()
                .map(|s| (s.name.clone(), s.slot, vn_core::layout::MemberSource::Field)),
        )
        .unwrap_or_else(|pair| collision(pair));

        ClassInfo {
            parent_args: Vec::new(),
            name,
            parent: parent_id,
            fields: out,
            statics,
            vtable,
            layout,
            constructor: None,
            import_binding: None,
        }
    }

    pub fn hide_fields(&mut self, hidden: &[Arc<str>]) {
        self.layout.hide_fields(hidden);
    }

    pub fn is_public_field(&self, name: &str) -> bool {
        self.layout.get_field(name).is_none_or(|field| field.public)
    }

    pub fn field(&self, name: &str) -> Option<&FieldInfo> {
        self.fields.iter().find(|f| f.name.as_ref() == name)
    }

    pub fn field_at(&self, slot: u16) -> Option<&FieldInfo> {
        self.fields.get(slot as usize)
    }

    pub fn static_slot(&self, name: &str) -> Option<u16> {
        self.statics
            .iter()
            .position(|s| s.name.as_ref() == name)
            .map(|i| i as u16)
    }

    pub fn static_at(&self, slot: u16) -> Option<&StaticInfo> {
        self.statics.get(slot as usize)
    }

    pub fn method_slot(&self, name: &str) -> Option<u16> {
        self.vtable
            .iter()
            .position(|e| e.name.as_ref() == name)
            .map(|i| i as u16)
    }

    pub fn method_at(&self, slot: u16) -> Option<&VtableEntry> {
        self.vtable.get(slot as usize)
    }
}

#[derive(Debug, Clone)]
pub struct VariantInfo {
    pub name: Arc<str>,
    pub tag: i64,
    pub payload: Vec<BackendTy>,
    pub field_names: Vec<Arc<str>>,
}

pub fn variant_global(enum_id: crate::EnumId, variant: &str) -> Arc<str> {
    Arc::from(format!(
        "{}{}.{variant}",
        vn_core::well_known::ENUM_VARIANT_PREFIX,
        enum_id.0
    ))
}

#[derive(Debug, Clone)]
pub struct EnumInfo {
    pub name: Arc<str>,
    pub origin: Option<Arc<str>>,
    pub variants: Vec<VariantInfo>,
    pub fields: Vec<FieldInfo>,
    pub members: Vec<VtableEntry>,
    pub statics: Vec<StaticInfo>,
    pub plain: bool,
    pub implements: Vec<Arc<str>>,
    pub type_variance: Vec<vn_core::Variance>,
}

impl EnumInfo {
    pub fn layout(&self) -> ClassLayout {
        let mut layout = ClassLayout::from_fields(&[]);
        layout.method_slots = self
            .members
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        layout.members = vn_core::layout::member_table(
            self.fields
                .iter()
                .map(|f| (f.name.clone(), f.slot, vn_core::layout::MemberSource::Field))
                .chain((0u16..).zip(&self.members).map(|(slot, entry)| {
                    (
                        entry.name.clone(),
                        slot,
                        vn_core::layout::MemberSource::Method,
                    )
                })),
        )
        .unwrap_or_else(|(a, b)| {
            panic!(
                "member selectors of `{a}` and `{b}` collide in enum `{}`",
                self.name
            )
        });
        layout.implements = self.implements.clone();
        layout.type_variance = self.type_variance.clone();
        layout
    }

    pub fn field(&self, name: &str) -> Option<&FieldInfo> {
        self.fields.iter().find(|f| f.name.as_ref() == name)
    }

    pub fn static_slot(&self, name: &str) -> Option<u16> {
        self.statics
            .iter()
            .position(|s| s.name.as_ref() == name)
            .map(|i| i as u16)
    }

    pub fn static_at(&self, slot: u16) -> Option<&StaticInfo> {
        self.statics.get(slot as usize)
    }

    pub fn payload_slot(&self, index: usize) -> u16 {
        (self.fields.len() + index) as u16
    }

    pub fn member_slot(&self, name: &str) -> Option<u16> {
        self.members
            .iter()
            .position(|m| m.name.as_ref() == name)
            .map(|slot| slot as u16)
    }

    pub fn member_at(&self, slot: u16) -> Option<&VtableEntry> {
        self.members.get(slot as usize)
    }

    pub fn variant_at(&self, tag: i64) -> Option<&VariantInfo> {
        self.variants.iter().find(|v| v.tag == tag)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Signature {
    pub params: Vec<BackendTy>,
    pub return_ty: BackendTy,

    pub has_rest: bool,
}

impl Signature {
    pub fn arity(&self) -> usize {
        self.params.len()
    }
}
