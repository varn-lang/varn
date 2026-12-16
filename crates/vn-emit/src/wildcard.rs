use rustc_hash::FxHashSet;
use std::sync::Arc;
use vn_core::ast::{AstArena, ExprKind};
use vn_core::AtomInterner;
use vn_sem::bind::BindResult;
use vn_sem::types::Type;
use vn_tir::{TirImport, TirImportKind, TirImportSpec};

pub(super) struct WildcardMembers {
    pub imports: Vec<TirImport>,
    pub types: Vec<(Arc<str>, Option<Type>)>,
}

pub(super) fn wildcard_members(
    bind: &BindResult,
    ast_arena: &AstArena,
    interner: &AtomInterner,
) -> WildcardMembers {
    let mut used: FxHashSet<(Arc<str>, Arc<str>)> = FxHashSet::default();
    for node in ast_arena.exprs() {
        let ExprKind::Member {
            object,
            property,
            computed: false,
            ..
        } = &node.kind
        else {
            continue;
        };
        let (ExprKind::Identifier { name: local }, ExprKind::Identifier { name: member }) = (
            &ast_arena.expr(*object).kind,
            &ast_arena.expr(*property).kind,
        ) else {
            continue;
        };
        used.insert((
            Arc::from(interner.resolve(*local)),
            Arc::from(interner.resolve(*member)),
        ));
    }
    let mut out = WildcardMembers {
        imports: Vec::new(),
        types: Vec::new(),
    };
    for wildcard in &bind.wildcard_imports {
        let mut specs = Vec::new();
        for member in &wildcard.members {
            if !used.contains(&(wildcard.local.clone(), member.name.clone())) {
                continue;
            }
            let key: Arc<str> = Arc::from(vn_core::well_known::wildcard_member_key(
                &wildcard.local,
                &member.name,
            ));
            out.types.push((key.clone(), member.ty));
            specs.push(TirImportSpec {
                local: key,
                kind: TirImportKind::Named(member.name.clone()),
                slot: None,
                variants: Vec::new(),
            });
        }
        if !specs.is_empty() {
            out.imports.push(TirImport {
                source: wildcard.source.clone(),
                is_type_only: false,
                specs,
            });
        }
    }
    out
}
