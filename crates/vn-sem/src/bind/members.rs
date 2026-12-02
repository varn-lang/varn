use crate::types::{ClassMemberInfo, DeclKind, Type};
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::Atom;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TypeMembers {
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub classes: FxHashMap<Arc<str>, ClassMemberInfo>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub interfaces: FxHashMap<Arc<str>, Vec<ClassMemberInfo>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub objects: FxHashMap<Atom, Vec<ClassMemberInfo>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub enums: FxHashMap<Arc<str>, Vec<ClassMemberInfo>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub namespaces: FxHashMap<Arc<str>, Vec<ClassMemberInfo>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub flattened: FxHashMap<Arc<str>, Vec<ClassMemberInfo>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted_nested")]
    pub getters: FxHashMap<Arc<str>, FxHashMap<Arc<str>, Type>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted_nested")]
    pub setters: FxHashMap<Arc<str>, FxHashMap<Arc<str>, Type>>,
}

impl TypeMembers {
    pub fn members(&self, kind: DeclKind, name: &str) -> Option<&Vec<ClassMemberInfo>> {
        match kind {
            DeclKind::Class => self.classes.get(name).map(|entry| &entry.members),
            DeclKind::Interface => self.interfaces.get(name),
            DeclKind::Namespace => self.namespaces.get(name),
            DeclKind::Enum => self.enums.get(name),
        }
    }
}

pub type VariantFields = FxHashMap<Arc<str>, FxHashMap<Arc<str>, Vec<(Arc<str>, Type)>>>;
