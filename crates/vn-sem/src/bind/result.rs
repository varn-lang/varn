use crate::cores::CoreMembers;
use crate::scope::{ScopeArena, ScopeId};
use crate::symbol::{Symbol, SymbolArena};
use crate::types::DeclKind;
use crate::types::{ClassMemberInfo, ClassMemberKind, Type};
use rustc_hash::FxHashMap;
use std::sync::Arc;

use super::extensions::Extensions;
use super::members::{TypeMembers, VariantFields};
use super::pending::PendingEnrich;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ClassParent {
    pub name: Arc<str>,
    pub origin: Option<Arc<str>>,
    pub args: Vec<Type>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct BindResult {
    pub arena: SymbolArena,
    pub scopes: ScopeArena,
    pub global_scope: ScopeId,
    #[serde(skip)]
    pub diagnostics: vn_core::DiagnosticBag,
    #[serde(skip)]
    pub interner: vn_core::AtomInterner,
    #[serde(skip, default)]
    pub ty_table: std::sync::Arc<crate::types::CheckerTyTable>,
    pub deps: Vec<Arc<str>>,
    #[serde(skip, default)]
    pub annotation_types: FxHashMap<vn_core::ast::AstId, Type>,
    #[serde(skip, default)]
    pub match_arm_scopes: FxHashMap<vn_core::ast::AstId, Vec<ScopeId>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted_nested")]
    pub class_methods: FxHashMap<Arc<str>, FxHashMap<Arc<str>, Type>>,
    pub type_members: TypeMembers,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub class_parents: FxHashMap<Arc<str>, ClassParent>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub class_interfaces: FxHashMap<Arc<str>, Vec<ClassParent>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub type_symbols: FxHashMap<Arc<str>, usize>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub type_param_variance: FxHashMap<Arc<str>, Vec<crate::compat::variance::Variance>>,
    pub source_file: Arc<str>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub decl_kinds: FxHashMap<Arc<str>, DeclKind>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub sum_type_variants: FxHashMap<Arc<str>, Vec<Arc<str>>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub enum_variant_tags: FxHashMap<Arc<str>, Vec<i64>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted")]
    pub sum_variant_parent: FxHashMap<Arc<str>, Arc<str>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted_nested")]
    pub sum_variant_fields: VariantFields,
    pub extensions: Extensions,
    #[serde(skip)]
    pub core: Option<Arc<CoreMembers>>,
    #[serde(skip)]
    pub pending_enrich: Vec<PendingEnrich>,
    #[serde(skip, default)]
    pub namespace_imports: Vec<NamespaceImport>,
    #[serde(skip, default)]
    pub wildcard_imports: Vec<WildcardImport>,
    #[serde(skip, default)]
    pub imported_forwards: FxHashMap<Arc<str>, Arc<crate::symbol::Forward>>,
    #[serde(skip, default)]
    pub declared_type_names: FxHashMap<vn_core::ast::AstId, Arc<str>>,
    #[serde(skip, default)]
    pub generic_type_uses: Vec<GenericTypeUse>,
    #[serde(skip, default)]
    pub shared_writes: SharedWrites,
}

#[derive(Clone, Debug, Default)]
pub struct SharedWrites {
    pub by_closures: rustc_hash::FxHashSet<crate::symbol::SymbolId>,
    pub on_captured: rustc_hash::FxHashSet<crate::symbol::SymbolId>,
}

#[derive(Clone, Debug)]
pub struct GenericTypeUse {
    pub range: vn_core::SourceRange,
    pub scope: ScopeId,
    pub ty: Type,
}

#[derive(Clone, Debug)]
pub struct NamespaceImport {
    pub binding: Arc<str>,
    pub hang: Arc<str>,
    pub exported: Arc<str>,
    pub members: Vec<NamespaceMember>,
}

#[derive(Clone, Debug)]
pub struct WildcardImport {
    pub local: Arc<str>,
    pub source: Arc<str>,
    pub members: Vec<WildcardMember>,
}

#[derive(Clone, Debug)]
pub struct WildcardMember {
    pub name: Arc<str>,
    pub kind: crate::symbol::SymbolKind,
    pub ty: Option<Type>,
    pub decode_op: Option<Arc<str>>,
}

#[derive(Clone, Debug)]
pub struct NamespaceMember {
    pub name: Arc<str>,
    pub ty: Option<Type>,
}

impl BindResult {
    pub fn classify_decl(&self, name: &str) -> Option<DeclKind> {
        self.decl_kinds.get(name).copied()
    }

    pub fn declares_type(&self, name: &str) -> bool {
        self.type_members.classes.contains_key(name)
            || self.type_members.interfaces.contains_key(name)
            || self.type_members.enums.contains_key(name)
            || self.type_members.namespaces.contains_key(name)
            || self.sum_type_variants.contains_key(name)
    }

    pub fn variant_fields(&self, enum_name: &str, variant: &str) -> Option<&Vec<(Arc<str>, Type)>> {
        self.sum_variant_fields.get(enum_name)?.get(variant)
    }

    pub fn enum_layout(&self, name: &str) -> Option<Vec<VariantLayout>> {
        let fields = |variant: &Arc<str>| {
            self.variant_fields(name, variant)
                .cloned()
                .unwrap_or_default()
        };
        let tag = |at: usize| {
            self.enum_variant_tags
                .get(name)
                .and_then(|tags| tags.get(at).copied())
                .unwrap_or(at as i64)
        };
        if let Some(variants) = self.sum_type_variants.get(name) {
            return Some(
                variants
                    .iter()
                    .enumerate()
                    .map(|(at, v)| VariantLayout {
                        name: v.clone(),
                        tag: tag(at),
                        fields: fields(v),
                    })
                    .collect(),
            );
        }
        let members = self.type_members.enums.get(name)?;
        Some(
            members
                .iter()
                .filter(|m| {
                    !m.is_static
                        && !matches!(
                            m.kind,
                            ClassMemberKind::Method
                                | ClassMemberKind::Getter
                                | ClassMemberKind::Setter
                                | ClassMemberKind::Constructor
                        )
                })
                .enumerate()
                .map(|(at, m)| VariantLayout {
                    name: m.name.clone(),
                    tag: tag(at),
                    fields: fields(&m.name),
                })
                .collect(),
        )
    }
}

#[derive(Clone, Debug)]
pub struct VariantLayout {
    pub name: Arc<str>,
    pub tag: i64,
    pub fields: Vec<(Arc<str>, Type)>,
}

impl BindResult {
    pub fn global_symbols(&self) -> impl Iterator<Item = &Symbol> {
        let scope = self.scopes.get(self.global_scope);
        scope.ordered.iter().map(|&id| self.arena.get(id))
    }

    fn shadows_core(&self, name: &str) -> bool {
        let scope = self.scopes.get(self.global_scope);
        self.declares_type(name)
            || self
                .interner
                .get(name)
                .and_then(|atom| scope.resolve(atom, &self.scopes))
                .is_some_and(|id| {
                    let symbol = self.arena.get(id);
                    symbol.kind == crate::symbol::SymbolKind::TypeAlias
                        && symbol.origin_module.is_none()
                })
    }

    fn core_unshadowed(&self, name: &str) -> Option<&CoreMembers> {
        self.core.as_deref().filter(|_| !self.shadows_core(name))
    }

    pub fn members_local(&self, kind: DeclKind, name: &str) -> Option<&Vec<ClassMemberInfo>> {
        self.type_members.members(kind, name).or_else(|| {
            self.core_unshadowed(name)
                .and_then(|core| core.types.members(kind, name))
        })
    }

    pub fn get_class_entry(&self, name: &str) -> Option<&ClassMemberInfo> {
        self.type_members.classes.get(name).or_else(|| {
            self.core_unshadowed(name)
                .and_then(|core| core.types.classes.get(name))
        })
    }

    pub fn get_class_methods_for(&self, name: &str) -> Option<&FxHashMap<Arc<str>, Type>> {
        self.class_methods.get(name).or_else(|| {
            self.core_unshadowed(name)
                .and_then(|core| core.class_methods.get(name))
        })
    }

    pub fn get_class_parent(&self, name: &str) -> Option<&ClassParent> {
        self.class_parents.get(name).or_else(|| {
            self.core_unshadowed(name)
                .and_then(|core| core.class_parents.get(name))
        })
    }

    pub fn type_symbol(&self, name: &str) -> Option<usize> {
        self.type_symbols.get(name).copied().or_else(|| {
            let atom = self.interner.get(name)?;
            self.scopes
                .get(self.global_scope)
                .resolve(atom, &self.scopes)
        })
    }

    pub fn get_class_interfaces(&self, name: &str) -> &[ClassParent] {
        self.class_interfaces
            .get(name)
            .map_or(&[][..], Vec::as_slice)
    }

    pub fn alias_declared_at(&self, offset: u32) -> Option<&crate::symbol::Symbol> {
        self.arena.all().iter().find(|symbol| {
            symbol.is_generic_alias() && symbol.offset == offset && self.declares(symbol)
        })
    }

    pub fn declares(&self, symbol: &crate::symbol::Symbol) -> bool {
        symbol.origin_module.is_none_or(|origin| {
            self.interner.try_resolve(origin) == Some(self.source_file.as_ref())
        })
    }

    pub fn generic_alias(&self, name: &str) -> Option<&crate::symbol::Symbol> {
        let atom = self.interner.get(name)?;
        let scope = self.scopes.get(self.global_scope);
        let id = scope.resolve(atom, &self.scopes)?;
        Some(self.arena.get(id)).filter(|symbol| symbol.is_generic_alias())
    }

    pub fn has_named_type(&self, name: &str) -> bool {
        self.type_members.classes.contains_key(name)
            || self.type_members.interfaces.contains_key(name)
            || self.type_members.namespaces.contains_key(name)
            || self.type_members.enums.contains_key(name)
            || self
                .core
                .as_ref()
                .map(|b| {
                    b.types.classes.contains_key(name)
                        || b.types.interfaces.contains_key(name)
                        || b.types.namespaces.contains_key(name)
                        || b.types.enums.contains_key(name)
                })
                .unwrap_or(false)
    }
}
