use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use vn_core::ast::ExprId;
use vn_sem::scope::ScopeId;
use vn_sem::symbol::SymbolId;
use vn_sem::types::Type;

use super::stmts::closure_effects::ClosureEffects;
use super::stmts::reassignment::MemberKey;

pub(crate) struct NarrowState {
    pub(crate) narrowed_types: FxHashMap<SymbolId, Vec<Type>>,
    pub(crate) member_narrowed: FxHashMap<MemberKey, Vec<Type>>,
    pub(crate) closure_effects: FxHashMap<SymbolId, ClosureEffects>,
    pub(crate) narrowings_cache: FxHashMap<(u32, bool, ScopeId), Vec<(SymbolId, Type)>>,
    pub(crate) child_indices: FxHashMap<ScopeId, usize>,
    pub(crate) namespace_bases: FxHashSet<ExprId>,
}

impl NarrowState {
    pub(crate) fn fresh() -> Self {
        Self {
            narrowed_types: FxHashMap::default(),
            member_narrowed: FxHashMap::default(),
            closure_effects: FxHashMap::default(),
            narrowings_cache: FxHashMap::default(),
            child_indices: FxHashMap::default(),
            namespace_bases: Default::default(),
        }
    }
}

pub(crate) struct InferState {
    pub(crate) infer_cache: FxHashMap<(vn_core::ast::ExprId, ScopeId, u32), Type>,
    pub(crate) infer_env_rev: u32,
    pub(crate) compat_cache: FxHashMap<(Type, Type, usize), bool>,
    pub(crate) type_node_cache: FxHashMap<(u32, usize), Type>,
    pub(crate) unknown_type_names: FxHashSet<vn_core::Atom>,
}

impl InferState {
    pub(crate) fn fresh() -> Self {
        Self {
            infer_cache: FxHashMap::default(),
            infer_env_rev: 0,
            compat_cache: FxHashMap::default(),
            type_node_cache: FxHashMap::default(),
            unknown_type_names: FxHashSet::default(),
        }
    }
}

pub(crate) type MemberTypeEntry = Option<(Type, crate::checker_expressions::members::MemberAuth)>;

pub(crate) struct MemberState {
    pub(crate) member_exists_cache: FxHashMap<(Type, Arc<str>), bool>,
    pub(crate) member_type_cache: FxHashMap<(Type, Arc<str>), MemberTypeEntry>,
    pub(crate) expected_object_members_cache: FxHashMap<Type, Vec<vn_sem::types::ObjectTypeMember>>,
    pub(crate) warned_deprecated: FxHashSet<(SymbolId, u32)>,
}

impl MemberState {
    pub(crate) fn fresh() -> Self {
        Self {
            member_exists_cache: FxHashMap::default(),
            member_type_cache: FxHashMap::default(),
            expected_object_members_cache: FxHashMap::default(),
            warned_deprecated: FxHashSet::default(),
        }
    }
}

pub(crate) struct GenericState {
    pub(crate) symbol_type_params_cache: FxHashMap<(Arc<str>, u8), Vec<Arc<str>>>,
    pub(crate) map_generics_cache: FxHashMap<(Type, Vec<Type>), Type>,
    pub(crate) active_type_params: FxHashSet<Arc<str>>,
    pub(crate) abstract_classes: FxHashSet<Arc<str>>,
}

impl GenericState {
    pub(crate) fn fresh() -> Self {
        Self {
            symbol_type_params_cache: FxHashMap::default(),
            map_generics_cache: FxHashMap::default(),
            active_type_params: FxHashSet::default(),
            abstract_classes: FxHashSet::default(),
        }
    }
}
