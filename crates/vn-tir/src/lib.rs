mod ty;

pub use ty::PortableTable;
pub use ty::{
    BackendTy, ClassId, DynReason, Elements, EnumId, FnId, LiteralStrId, LocalId, ModuleId,
    ShapeField, ShapeId, SigId, TyId, TyListId, TyTable, UnionId, UniqueBase, UniqueId,
};
pub use ty::{ParamId, ParamOwner, TypeParamInfo};

mod resolution;
pub use resolution::Resolution;

mod node;
pub use node::{
    CheckKind, Span, TirArg, TirArrayEl, TirExpr, TirExprKind, TirObjectEntry, TirStmt, TirUnOp,
    TirUpvalue,
};

mod module;
pub use module::{
    TirBinding, TirClassAccessor, TirClassDef, TirClassMember, TirExport, TirFunction, TirImport,
    TirImportKind, TirImportSpec, TirImportedVariant, TirModule, TirPropertyDecorator, TirSlot,
    TirVariantDef,
};

mod tables;
pub use tables::{
    variant_global, Ancestry, ClassInfo, EnumInfo, FieldInfo, Signature, StaticInfo, VariantInfo,
    VtableEntry,
};

mod verify;
pub use verify::{verify_module, VerifyError};

mod coverage;
pub use coverage::{Coverage, Loss};

pub mod binding;
pub mod children;
pub mod globals;
pub mod inlinable;
pub mod link;
pub mod package;
mod registry;
pub mod walk;
pub use registry::{ClassRegistry, ClassRegistryBuilder, GlobalClassId};
