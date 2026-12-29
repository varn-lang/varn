use crate::bind::BindResult;
use crate::scope::ScopeId;
use crate::semantic_info::{CallResolution, MemberResolution};
use crate::symbol::SymbolId;
use crate::types::{ClassMemberInfo, Type};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct ExprInfo {
    pub ty: Type,
    pub symbol_id: Option<SymbolId>,
}

#[derive(Clone, Debug)]
pub struct TypeEntry {
    pub ty: Type,
    pub start: u32,
    pub end: u32,
    pub seq: u32,
    pub symbol_id: Option<SymbolId>,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct ScopeSpan {
    pub start: u32,
    pub end: u32,
    pub scope: ScopeId,
}

#[derive(Clone, Copy, Debug)]
pub struct CheckedParam {
    pub ty: Type,
    pub optional: bool,
    pub is_rest: bool,
}

#[derive(Clone, Debug)]
pub struct ForeignEnum {
    pub name: Arc<str>,
    pub origin: Arc<str>,
    pub type_params: Vec<Arc<str>>,
    pub variants: Vec<ForeignVariant>,
    pub members: Vec<ForeignEnumMember>,
}

#[derive(Clone, Debug)]
pub struct ForeignVariant {
    pub name: Arc<str>,
    pub tag: i64,
    pub fields: Vec<(Arc<str>, Type)>,
}

#[derive(Clone, Debug)]
pub struct ForeignEnumMember {
    pub kind: crate::types::ClassMemberKind,
    pub name: Arc<str>,
    pub ty: Type,
    pub offset: u32,
    pub is_static: bool,
    pub is_abstract: bool,
    pub takes_type_args: bool,
}

#[derive(Clone, Debug)]
pub struct InheritedField {
    pub name: Arc<str>,
    pub ty: Type,
    pub optional: bool,
    pub public: bool,
}

#[derive(Clone, Debug)]
pub struct ForeignVtableEntry {
    pub key: Arc<str>,
    pub ty: Type,
    pub accessor: Option<vn_core::AccessorKind>,
    pub takes_type_args: bool,
}

#[derive(Clone, Debug)]
pub struct ForeignStatic {
    pub kind: crate::types::ClassMemberKind,
    pub name: Arc<str>,
    pub ty: Type,
    pub optional: bool,
    pub takes_type_args: bool,
}

#[derive(Clone, Debug)]
pub struct ForeignClass {
    pub name: Arc<str>,
    pub origin: Arc<str>,
    pub fields: Vec<InheritedField>,
    pub vtable: Vec<ForeignVtableEntry>,
    pub statics: Vec<ForeignStatic>,
    pub constructor: Option<Type>,
    pub import_binding: Option<Arc<str>>,
    pub is_struct: bool,
    pub parent: Option<(Arc<str>, Arc<str>)>,
    pub parent_args: Vec<Type>,
    pub type_params: Vec<Arc<str>>,
}

#[derive(Clone, Debug)]
pub struct ReducedUnion {
    pub members: crate::types::TyListId,
    pub kept: Vec<crate::types::CheckerTyId>,
}

#[derive(Clone, Debug)]
pub struct RestFields {
    pub ty: Type,
    pub fields: Vec<(Arc<str>, Type)>,
}

#[derive(Clone, Debug, Default)]
pub struct Desugarings {
    pub shapes: Vec<ResolvedShape>,
    pub reduced_unions: Vec<ReducedUnion>,
    pub extension_calls: FxHashMap<u32, Arc<str>>,
    pub typed_extensions: FxHashSet<u32>,
    pub extension_type_args: FxHashMap<u32, Vec<Type>>,
    pub extension_members: FxHashMap<u32, Arc<str>>,
    pub extension_bound: FxHashMap<u32, Arc<str>>,
    pub extension_set_members: FxHashMap<u32, Arc<str>>,
    pub operator_calls: FxHashMap<vn_core::ast::AstId, Option<Arc<str>>>,
    pub compound_operator_calls: FxHashMap<vn_core::ast::AstId, Option<Arc<str>>>,
    pub value_field_places: FxHashSet<vn_core::ast::AstId>,
    pub keyed_members: FxHashSet<u32>,
    pub spread_fields: FxHashMap<vn_core::ast::AstId, Vec<(Arc<str>, Type)>>,
    pub rest_fields: FxHashMap<u32, RestFields>,
    pub decoded_calls: FxHashSet<vn_core::ast::AstId>,
    pub foreign_enums: Vec<ForeignEnum>,
    pub call_params: FxHashMap<vn_core::ast::AstId, Vec<CheckedParam>>,
    pub chained_results: FxHashMap<vn_core::ast::AstId, Type>,
    pub inherited_getters: FxHashSet<u32>,
    pub inherited_fields: FxHashSet<u32>,
    pub foreign_classes: Vec<ForeignClass>,
    pub declared_interfaces: std::collections::BTreeMap<Arc<str>, Vec<Arc<str>>>,
    pub foreign_inherited_fields: std::collections::BTreeMap<Arc<str>, Vec<InheritedField>>,
    pub match_arm_subjects: FxHashMap<vn_core::ast::AstId, Vec<Type>>,
    pub for_of_plans: FxHashMap<vn_core::ast::AstId, ForOfPlan>,
    pub spread_methods: FxHashMap<u32, vn_core::MemberKey>,
    pub call_type_args: FxHashMap<vn_core::ast::AstId, Vec<Type>>,
    pub typed_calls: FxHashSet<vn_core::ast::AstId>,
    pub open_results: FxHashMap<vn_core::ast::AstId, Vec<Arc<str>>>,
    pub value_instances: FxHashMap<vn_core::ast::AstId, ValueInstance>,
    pub getter_type_args: FxHashMap<u32, Vec<Type>>,
    pub setter_type_args: FxHashMap<u32, Vec<Type>>,
    pub bound_type_args: FxHashMap<u32, Vec<Type>>,
    pub operator_type_args: FxHashMap<vn_core::ast::AstId, Vec<Type>>,
}

#[derive(Clone, Copy, Debug)]
pub enum ShapeKind {
    Interface,
    Record,
}

#[derive(Clone, Debug)]
pub struct ResolvedShape {
    pub ty: Type,
    pub kind: ShapeKind,
    pub name: Arc<str>,
    pub interface: Option<Arc<str>>,
    pub fields: Vec<ClassMemberInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForOfPlan {
    Collection {
        method: Option<vn_core::MemberKey>,
        elem: Type,
    },
    Entries {
        key: Type,
        value: Type,
        entry: Type,
    },
    IntRange,
    Text,
    Protocol {
        iterator: Option<Type>,
        next: Type,
        step: Type,
    },
}

impl ForOfPlan {
    pub fn step(&self) -> Option<&Type> {
        match self {
            Self::Protocol { step, .. } => Some(step),
            Self::Collection { .. } | Self::Entries { .. } | Self::IntRange | Self::Text => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TestTarget {
    pub name: Arc<str>,
    pub file: Arc<str>,
    pub is_async: bool,
}

pub struct CheckResult {
    pub bind: BindResult,
    pub diagnostics: vn_core::DiagnosticBag,
    pub expr_types: FxHashMap<u32, ExprInfo>,
    pub flattened_members: FxHashMap<Arc<str>, Vec<ClassMemberInfo>>,
    pub profile: CheckProfile,
    pub node_scopes: FxHashMap<u32, ScopeId>,
    pub scope_spans: Vec<ScopeSpan>,
    pub symbol_types: FxHashMap<SymbolId, Type>,
    pub member_resolutions: FxHashMap<u32, MemberResolution>,
    pub call_resolutions: FxHashMap<u32, CallResolution>,
    pub match_gaps: FxHashMap<vn_core::ast::AstId, crate::semantic_info::MatchGap>,
    pub expr_table: FxHashMap<vn_core::ast::AstId, TypeEntry>,
    pub call_mappings: FxHashMap<vn_core::ast::AstId, Vec<Option<usize>>>,
    pub desugar: Desugarings,
    pub test_targets: Vec<TestTarget>,
}

impl CheckResult {
    pub fn scope_at_offset(&self, cursor_offset: u32) -> ScopeId {
        let mut best_scope = self.bind.global_scope;
        let mut best_span_len = u32::MAX;
        for span in &self.scope_spans {
            if cursor_offset >= span.start && cursor_offset <= span.end {
                let span_len = span.end.saturating_sub(span.start);
                if span_len < best_span_len {
                    best_span_len = span_len;
                    best_scope = span.scope;
                }
            }
        }
        best_scope
    }

    pub fn resolve_at(&self, name: &str, cursor_offset: u32) -> Option<(SymbolId, Type)> {
        let scope_id = self.scope_at_offset(cursor_offset);
        let scope = self.bind.scopes.get(scope_id);
        let atom = self.bind.interner.get(name)?;
        let sym_id = scope.resolve(atom, &self.bind.scopes)?;
        let ty = self
            .symbol_types
            .get(&sym_id)
            .cloned()
            .or_else(|| self.bind.arena.get(sym_id).ty)
            .unwrap_or(Type::Unknown);
        Some((sym_id, ty))
    }
}

#[derive(Clone, Debug, Default)]
pub struct CheckProfile {
    pub load_globals: Duration,
    pub bind: Duration,
    pub merge_core_members: Duration,
    pub enrich_call_returns: Duration,
    pub init: Duration,
    pub check_stmts: Duration,
    pub collect_annotations: Duration,
    pub finalize: Duration,
    pub cleanup: Duration,
}

#[derive(Clone, Debug, Default)]
pub struct Interrupt(Arc<AtomicBool>);

impl Interrupt {
    pub fn request(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_requested(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Debug, Default)]
pub struct CheckOptions {
    pub record_types: bool,
    pub declarations_only: bool,
    pub interrupt: Interrupt,
}

impl CheckOptions {
    pub fn compile() -> Self {
        Self::default()
    }

    pub fn tooling() -> Self {
        Self {
            record_types: true,
            declarations_only: false,
            interrupt: Interrupt::default(),
        }
    }

    pub fn outline() -> Self {
        Self {
            record_types: false,
            declarations_only: true,
            interrupt: Interrupt::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ValueInstance {
    pub ty: Type,
    pub args: Vec<Type>,
}
