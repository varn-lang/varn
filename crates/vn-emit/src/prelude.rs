use rustc_hash::FxHashSet;
use std::sync::Arc;
use vn_core::ast::{AstArena, ExprKind};
use vn_core::AtomInterner;
use vn_modules::layer::Layer;
use vn_tir::{TirImport, TirImportKind, TirImportSpec};

pub(super) fn prelude_imports(
    library: &vn_modules::library::Library,
    module: &str,
    declared: &FxHashSet<Arc<str>>,
    bind: &vn_sem::bind::BindResult,
    ast_arena: &AstArena,
    interner: &AtomInterner,
) -> Vec<TirImport> {
    if library.layer_of_file(module) == Layer::Core {
        return Vec::new();
    }
    let used: FxHashSet<&str> = ast_arena
        .exprs()
        .filter_map(|e| match &e.kind {
            ExprKind::Identifier { name } => interner.try_resolve(*name),
            ExprKind::IntLiteral { .. }
            | ExprKind::FloatLiteral { .. }
            | ExprKind::BigIntLiteral { .. }
            | ExprKind::DecimalLiteral { .. }
            | ExprKind::StrLiteral { .. }
            | ExprKind::CharLiteral { .. }
            | ExprKind::BoolLiteral { .. }
            | ExprKind::NullLiteral
            | ExprKind::Template { .. }
            | ExprKind::TaggedTemplate { .. }
            | ExprKind::Missing
            | ExprKind::This
            | ExprKind::ImportMeta(_)
            | ExprKind::Super
            | ExprKind::Array { .. }
            | ExprKind::Object { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Update { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Member { .. }
            | ExprKind::Call { .. }
            | ExprKind::New { .. }
            | ExprKind::Function { .. }
            | ExprKind::Arrow { .. }
            | ExprKind::Sequence { .. }
            | ExprKind::Paren { .. }
            | ExprKind::Await { .. }
            | ExprKind::Yield { .. }
            | ExprKind::Spread { .. }
            | ExprKind::Pipeline { .. }
            | ExprKind::Range { .. }
            | ExprKind::NonNull { .. }
            | ExprKind::Try { .. }
            | ExprKind::As { .. }
            | ExprKind::Match { .. }
            | ExprKind::Is { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => None,
        })
        .collect();
    library
        .prelude_modules()
        .map(|spec| TirImport {
            source: Arc::from(spec.id),
            is_type_only: false,
            specs: spec
                .code_exports
                .iter()
                .filter(|name| {
                    used.contains(**name)
                        && !declared.contains(**name)
                        && !bind.type_members.enums.contains_key(**name)
                        && !bind.type_members.classes.contains_key(**name)
                })
                .map(|name| TirImportSpec {
                    local: Arc::from(*name),
                    kind: TirImportKind::Named(Arc::from(*name)),
                    slot: None,
                    variants: Vec::new(),
                })
                .collect(),
        })
        .filter(|import| !import.specs.is_empty())
        .collect()
}
