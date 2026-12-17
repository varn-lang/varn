mod async_fn;
mod class_member_impl;
mod components;
mod context;
mod core_nominal;
mod display;
mod extension_key;
pub mod interned;
pub mod numeric_literal;
pub mod numeric_ops;
mod object_member_impl;
mod type_algebra;
mod type_impl;
mod value_product;

pub use async_fn::{
    async_fn_return, awaited, callable_return, declared_generator, generator_of, is_awaitable,
    yielded_by,
};
pub use interned::{
    CheckerTyId, CheckerTyTable, FunctionTypeId, InternedTypeKind, ObjectMembersId, TyListId,
    TySlice,
};
pub use value_product::{is_reference_object, is_struct, is_value_product};

use crate::symbol::{SymbolArena, SymbolKind};
use rustc_hash::FxHashMap;
use std::fmt;
use std::sync::Arc;
use vn_core::ast::operators::Visibility;
use vn_core::TypeKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Type(pub CheckerTyId);

impl Type {
    pub const fn resolved(id: CheckerTyId) -> Self {
        Type(id)
    }

    pub fn id(&self) -> CheckerTyId {
        self.0
    }

    pub fn kind(&self, table: &CheckerTyTable) -> InternedTypeKind {
        table.get(self.0)
    }

    pub fn is_error(&self) -> bool {
        self.0 == CheckerTyId::ERROR
    }
}

impl Default for Type {
    fn default() -> Self {
        Type::Unknown
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct FunctionParam {
    pub name: Option<Arc<str>>,
    pub ty: CheckerTyId,
    pub optional: bool,
    pub is_rest: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct FunctionType {
    pub params: Vec<FunctionParam>,
    pub return_type: CheckerTyId,
    pub is_arrow: bool,
    pub type_params: Vec<Arc<str>>,
    pub type_param_defaults: Vec<Option<CheckerTyId>>,
    pub type_param_constraints: Vec<Option<CheckerTyId>>,
}

#[derive(Clone, Debug, Default)]
pub struct TypeParamSignature {
    pub names: Vec<Arc<str>>,
    pub defaults: Vec<Option<CheckerTyId>>,
    pub constraints: Vec<Option<CheckerTyId>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ObjectTypeMember {
    Property {
        name: Arc<str>,
        ty: CheckerTyId,
        optional: bool,
        readonly: bool,
    },
    Method {
        name: Arc<str>,
        params: Vec<FunctionParam>,
        return_type: CheckerTyId,
        optional: bool,
        is_arrow: bool,
        type_params: Vec<Arc<str>>,
    },
    Callable {
        params: Vec<FunctionParam>,
        return_type: CheckerTyId,
        is_arrow: bool,
    },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum DeclKind {
    Enum,
    Class,
    Interface,
    Namespace,
}

impl DeclKind {
    pub fn label(&self) -> &'static str {
        match self {
            DeclKind::Class => vn_core::TokenKind::Class.as_str(),
            DeclKind::Interface => vn_core::TokenKind::Interface.as_str(),
            DeclKind::Namespace => vn_core::TokenKind::Namespace.as_str(),
            DeclKind::Enum => vn_core::TokenKind::Enum.as_str(),
        }
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum ClassMemberKind {
    Constructor,
    Method,
    Function,
    #[default]
    Property,
    Variable,
    Getter,
    Setter,
    Type(DeclKind),
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ClassMemberInfo {
    pub name: Arc<str>,
    pub kind: ClassMemberKind,
    pub is_async: bool,
    pub is_generator: bool,
    pub is_static: bool,
    pub is_optional: bool,
    pub line: u32,
    pub col: u32,
    pub offset: u32,
    pub ty: Type,
    pub members: Vec<ClassMemberInfo>,
    pub visibility: Option<Visibility>,
    pub is_abstract: bool,
    pub is_readonly: bool,
    pub is_override: bool,
    pub is_builtin_or_intrinsic: bool,
    pub is_struct: bool,
    pub declares_constructor: bool,
    pub symbol_id: Option<usize>,
    pub doc: Option<Arc<str>>,
    pub is_pure: bool,
    pub symbol_kind: Option<SymbolKind>,
    pub has_init: bool,
    pub takes_type_args: bool,
}

impl ClassMemberInfo {
    pub fn is_declared_by(&self, class: &ClassMemberInfo) -> bool {
        self.offset >= class.offset
    }

    pub fn backfill_effects(&mut self, arena: &SymbolArena) {
        if let Some(sid) = self.symbol_id
            && let Some(sym) = arena.all().get(sid)
        {
            self.is_pure = sym.is_pure;
            self.symbol_kind = Some(sym.kind);
        }
        for m in &mut self.members {
            m.backfill_effects(arena);
        }
    }
}

pub use context::TypeContext;

impl ObjectTypeMember {
    pub fn name(&self) -> &str {
        match self {
            ObjectTypeMember::Property { name, .. } => name.as_ref(),
            ObjectTypeMember::Method { name, .. } => name.as_ref(),
            ObjectTypeMember::Callable { .. } => "",
        }
    }
}
