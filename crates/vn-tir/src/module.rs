use crate::node::{Span, TirExpr, TirStmt};
use crate::ty::{BackendTy, ClassId, EnumId, FnId, SigId, TyTable};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TirSlot {
    Param(u32),
    Local(u32),
    Capture(u32),
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TirBinding {
    pub name: Arc<str>,
    pub slot: TirSlot,
    pub visible: Span,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TirFunction {
    pub name: Arc<str>,
    pub sig: SigId,
    pub params: Vec<BackendTy>,
    pub return_ty: BackendTy,
    pub locals: Vec<BackendTy>,
    pub bindings: Vec<TirBinding>,
    pub body: Vec<TirStmt>,
    pub has_this: bool,
    pub this_class: Option<ClassId>,

    pub is_async: bool,
    pub is_generator: bool,

    pub has_rest: bool,

    pub force_inline: bool,

    pub type_args_param: Option<u32>,

    pub type_captures: Vec<u32>,

    pub type_scopes: Vec<crate::ParamOwner>,
}

impl TirFunction {
    pub fn body_return_ty(&self, types: &TyTable) -> BackendTy {
        if self.is_generator {
            return BackendTy::Void;
        }
        if self.is_async
            && let BackendTy::Task(result) = self.return_ty
        {
            return types.get(result);
        }
        self.return_ty
    }
}

#[derive(Debug, Clone, Default)]
pub struct TirClassDef {
    pub name: Arc<str>,

    pub is_abstract: bool,

    pub class_id: Option<ClassId>,
    pub enum_id: Option<EnumId>,

    pub parent: Option<ClassId>,

    pub prelude: Vec<TirStmt>,

    pub super_class: Option<TirExpr>,

    pub statics: Vec<(Arc<str>, Option<TirExpr>)>,

    pub methods: Vec<TirClassMember>,

    pub accessors: Vec<TirClassAccessor>,

    pub decorators: Vec<TirExpr>,

    pub property_decorators: Vec<TirPropertyDecorator>,

    pub static_blocks: Vec<FnId>,

    pub variants: Vec<TirVariantDef>,

    pub field_defaults: Vec<(u16, TirExpr)>,
}

#[derive(Debug, Clone, Copy)]
pub struct InstanceMember<'a> {
    pub func: FnId,
    pub decorators: &'a [TirExpr],
}

impl TirClassDef {
    pub fn instance_member(&self, name: &str) -> Option<InstanceMember<'_>> {
        if let Some((kind, property)) = vn_core::AccessorKind::of_key(name) {
            return self
                .accessors
                .iter()
                .find(|a| !a.is_static && a.kind == kind && a.key.as_ref() == property)
                .map(|a| InstanceMember {
                    func: a.func,
                    decorators: &a.decorators,
                });
        }
        self.methods
            .iter()
            .find(|m| !m.is_static && m.key.as_ref() == name)
            .map(|m| InstanceMember {
                func: m.func,
                decorators: &m.decorators,
            })
    }
}

#[derive(Debug, Clone)]
pub struct TirClassMember {
    pub key: Arc<str>,
    pub func: FnId,
    pub is_static: bool,
    pub is_private: bool,

    pub decorators: Vec<TirExpr>,
}

#[derive(Debug, Clone)]
pub struct TirClassAccessor {
    pub key: Arc<str>,
    pub func: FnId,
    pub kind: vn_core::AccessorKind,
    pub is_static: bool,

    pub decorators: Vec<TirExpr>,
}

#[derive(Debug, Clone)]
pub struct TirPropertyDecorator {
    pub key: Arc<str>,
    pub is_static: bool,
    pub decorators: Vec<TirExpr>,
}

#[derive(Debug, Clone)]
pub struct TirVariantDef {
    pub name: Arc<str>,
    pub tag: i64,
    pub fields: Vec<Arc<str>>,
    pub const_args: Option<Vec<TirExpr>>,
}

#[derive(Debug, Clone)]
pub enum TirImportKind {
    Named(Arc<str>),
    Namespace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TirImportedVariant {
    pub slot: u16,
    pub global: u32,
}

#[derive(Debug, Clone)]
pub struct TirImportSpec {
    pub local: Arc<str>,
    pub kind: TirImportKind,
    pub slot: Option<u16>,
    pub variants: Vec<TirImportedVariant>,
}

#[derive(Debug, Clone)]
pub struct TirImport {
    pub source: Arc<str>,
    pub is_type_only: bool,
    pub specs: Vec<TirImportSpec>,
}

#[derive(Debug, Clone)]
pub struct TirExport {
    pub exported: Arc<str>,
    pub local: Arc<str>,

    pub reexport_from: Option<Arc<str>>,

    pub namespace: bool,
}

#[derive(Debug)]
pub struct TirModule {
    pub source_file: Arc<str>,
    pub imports: Vec<TirImport>,
    pub exports: Vec<TirExport>,
    pub types: TyTable,
    pub classes: Vec<crate::tables::ClassInfo>,
    pub class_origins: Vec<Option<Arc<str>>>,
    pub enums: Vec<crate::tables::EnumInfo>,
    pub functions: Vec<TirFunction>,
    pub globals: Vec<BackendTy>,

    pub global_names: Vec<Arc<str>>,

    pub rebound_globals: Arc<rustc_hash::FxHashSet<u32>>,

    pub class_defs: Vec<TirClassDef>,
    pub top_level: TirFunction,

    pub enum_fast_paths: std::collections::BTreeMap<(EnumId, Arc<str>), FnId>,
}

impl TirModule {
    pub fn class(&self, id: ClassId) -> Option<&crate::tables::ClassInfo> {
        self.classes.get(id.0 as usize)
    }
    pub fn enum_info(&self, id: EnumId) -> Option<&crate::tables::EnumInfo> {
        self.enums.get(id.0 as usize)
    }
    pub fn signature(&self, id: SigId) -> Option<&crate::tables::Signature> {
        self.types.signature(id)
    }
    pub fn function(&self, id: FnId) -> Option<&TirFunction> {
        self.functions.get(id.0 as usize)
    }
}
