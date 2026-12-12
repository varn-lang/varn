use crate::bind::BindResult;
use crate::types::TySlice;

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct PortableModule {
    pub(crate) exports: crate::exports::ExportMap,
    pub(crate) bind: BindResult,
    pub(crate) names: Vec<Box<str>>,
    pub(crate) types: TySlice,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct PortableCore {
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub(crate) symbols: rustc_hash::FxHashMap<std::sync::Arc<str>, crate::symbol::Symbol>,
    pub(crate) extensions: crate::bind::Extensions,
    #[serde(serialize_with = "crate::portable::canonical::sorted_nested")]
    pub(crate) class_methods: rustc_hash::FxHashMap<
        std::sync::Arc<str>,
        rustc_hash::FxHashMap<std::sync::Arc<str>, crate::types::Type>,
    >,
    pub(crate) types: crate::bind::TypeMembers,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub(crate) class_parents: rustc_hash::FxHashMap<std::sync::Arc<str>, crate::bind::ClassParent>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub(crate) class_type_params:
        rustc_hash::FxHashMap<std::sync::Arc<str>, Vec<std::sync::Arc<str>>>,
    pub(crate) names: Vec<Box<str>>,
    pub(crate) table: TySlice,
}
