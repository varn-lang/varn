use rustc_hash::FxHashSet;
use std::sync::Arc;
use vn_core::ast::{AstArena, ExprId, ExprKind};
use vn_core::AtomInterner;
use vn_sem::bind::BindResult;
use vn_sem::types::Type;
use vn_tir::{TirImport, TirImportKind, TirImportSpec};

pub(super) struct WildcardMembers {
    pub imports: Vec<TirImport>,
    pub types: Vec<(Arc<str>, Option<Type>)>,
    pub type_objects: FxHashSet<Arc<str>>,
}

pub(super) fn rooted_path(
    ast_arena: &AstArena,
    interner: &AtomInterner,
    object: ExprId,
    property: ExprId,
) -> Option<(Arc<str>, String)> {
    let ExprKind::Identifier { name: member } = &ast_arena.expr(property).kind else {
        return None;
    };
    let member = interner.resolve(*member);
    if let ExprKind::Identifier { name: root } = &ast_arena.expr(object).kind {
        return Some((Arc::from(interner.resolve(*root)), member.to_owned()));
    }
    let ExprKind::Member {
        object,
        property,
        computed: false,
        optional: false,
    } = &ast_arena.expr(object).kind
    else {
        return None;
    };
    let (root, outer) = rooted_path(ast_arena, interner, *object, *property)?;
    Some((
        root,
        crate::namespaces::scoped_name(Some(&outer), member).to_string(),
    ))
}

pub(super) fn wildcard_members(
    bind: &BindResult,
    ast_arena: &AstArena,
    interner: &AtomInterner,
) -> WildcardMembers {
    let used: FxHashSet<(Arc<str>, String)> = ast_arena
        .exprs()
        .filter_map(|node| {
            let ExprKind::Member {
                object,
                property,
                computed: false,
                ..
            } = &node.kind
            else {
                return None;
            };
            rooted_path(ast_arena, interner, *object, *property)
        })
        .collect();
    let mut out = WildcardMembers {
        imports: Vec::new(),
        types: Vec::new(),
        type_objects: FxHashSet::default(),
    };
    for wildcard in &bind.wildcard_imports {
        let mut specs = Vec::new();
        for member in &wildcard.members {
            if !used.contains(&(wildcard.local.clone(), member.name.to_string())) {
                continue;
            }
            let key: Arc<str> = Arc::from(vn_core::well_known::wildcard_member_key(
                &wildcard.local,
                &member.name,
            ));
            out.types.push((key.clone(), member.ty));
            if crate::decl_classify::declares_type_object(member.kind) {
                out.type_objects.insert(key.clone());
            }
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
