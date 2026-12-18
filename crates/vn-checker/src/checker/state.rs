use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use vn_core::ast::ExprId;
use vn_core::Atom;
use vn_sem::scope::ScopeId;
use vn_sem::symbol::SymbolId;
use vn_sem::types::Type;

use super::places::Place;
use super::stmts::closure_effects::ClosureEffects;

#[derive(Default)]
pub(crate) struct ConditionAlias {
    pub(crate) when_true: Vec<(Place, Type)>,
    pub(crate) when_false: Vec<(Place, Type)>,
}

pub(crate) struct NarrowState {
    pub(crate) narrowed: FxHashMap<Place, Vec<Type>>,
    pub(crate) aliases: FxHashMap<SymbolId, ConditionAlias>,
    pub(crate) closure_effects: FxHashMap<SymbolId, ClosureEffects>,
    pub(crate) child_indices: FxHashMap<ScopeId, usize>,
    pub(crate) namespace_bases: FxHashSet<ExprId>,
}

impl NarrowState {
    pub(crate) fn fresh() -> Self {
        Self {
            narrowed: FxHashMap::default(),
            aliases: FxHashMap::default(),
            closure_effects: FxHashMap::default(),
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
    pub(crate) positional_tuples: FxHashSet<u32>,
}

impl InferState {
    pub(crate) fn fresh() -> Self {
        Self {
            infer_cache: FxHashMap::default(),
            infer_env_rev: 0,
            compat_cache: FxHashMap::default(),
            type_node_cache: FxHashMap::default(),
            unknown_type_names: FxHashSet::default(),
            positional_tuples: FxHashSet::default(),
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

pub(crate) type GenericsKey = (Type, Vec<(Arc<str>, Type)>);

pub(crate) struct GenericState {
    pub(crate) symbol_type_params_cache: FxHashMap<(Arc<str>, u8), Vec<Arc<str>>>,
    pub(crate) map_generics_cache: FxHashMap<GenericsKey, Type>,
    pub(crate) active_type_params: FxHashSet<Arc<str>>,
    pub(crate) unforwarded_type_params: Vec<Arc<str>>,
    pub(crate) static_hidden_type_params: FxHashSet<Arc<str>>,
    pub(crate) abstract_classes: FxHashSet<Arc<str>>,
}

impl GenericState {
    pub(crate) fn fresh() -> Self {
        Self {
            symbol_type_params_cache: FxHashMap::default(),
            map_generics_cache: FxHashMap::default(),
            active_type_params: FxHashSet::default(),
            unforwarded_type_params: Vec::new(),
            static_hidden_type_params: FxHashSet::default(),
            abstract_classes: FxHashSet::default(),
        }
    }
}

pub(crate) struct CursorState {
    pub(crate) current_scope: ScopeId,
    pub(crate) expected_return_type: Option<Type>,
    pub(crate) current_class: Option<Arc<str>>,
    pub(crate) extension_self: Option<Type>,
    pub(crate) owner_lookup_depth: u32,
    pub(crate) is_assignment_target: bool,
    pub(crate) super_reachable: bool,
    pub(crate) callee_position: bool,
    pub(crate) in_pipeline_rhs: bool,
    pub(crate) pipeline_value_type: Option<Type>,
    pub(crate) expected_type: Option<Type>,
    pub(crate) expected_pending: bool,
    pub(crate) expected_owner: Option<u32>,
    pub(crate) expected_forwarded: Vec<u32>,
    pub(crate) yielded_types: Option<Vec<Type>>,
    pub(crate) declared_yield: Option<Type>,
    pub(crate) in_generator: bool,
    pub(crate) in_constructor: bool,
    pub(crate) loop_depth: u32,
    pub(crate) statement_position: Option<ExprId>,
    pub(crate) switch_depth: u32,
    pub(crate) in_function: bool,
    pub(crate) predicate_subjects: Vec<Atom>,
    pub(crate) assert_body_pending: bool,
    pub(crate) in_async: bool,
    pub(crate) pure_scope: Option<ScopeId>,
    pub(crate) declaring_host: bool,
    pub(crate) exporting: bool,
}

impl CursorState {
    pub(crate) fn fresh(current_scope: ScopeId) -> Self {
        Self {
            current_scope,
            expected_return_type: None,
            current_class: None,
            extension_self: None,
            owner_lookup_depth: 0,
            is_assignment_target: false,
            super_reachable: false,
            callee_position: false,
            in_pipeline_rhs: false,
            pipeline_value_type: None,
            expected_type: None,
            expected_pending: false,
            expected_owner: None,
            expected_forwarded: Vec::new(),
            yielded_types: None,
            declared_yield: None,
            in_generator: false,
            in_constructor: false,
            loop_depth: 0,
            statement_position: None,
            switch_depth: 0,
            in_function: false,
            predicate_subjects: Vec::new(),
            assert_body_pending: false,
            in_async: true,
            pure_scope: None,
            declaring_host: false,
            exporting: false,
        }
    }
}
