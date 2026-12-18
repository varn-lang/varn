use super::*;

pub(in super::super) fn top_level_extensions<'a>(
    program: &'a Program,
    ast_arena: &'a AstArena,
) -> Vec<(&'a vn_core::ast::ExtensionDecl, bool)> {
    program
        .body
        .iter()
        .filter_map(|&stmt| {
            let StmtKind::Decl(d) = &ast_arena.stmt(stmt).kind else {
                return None;
            };
            match d.as_ref() {
                Decl::Extension(ext) => Some((ext, false)),
                Decl::Export(vn_core::ast::ExportDecl::Decl { declaration, .. }) => {
                    match declaration.as_ref() {
                        Decl::Extension(ext) => Some((ext, true)),
                        Decl::Variable(_)
                        | Decl::Function(_)
                        | Decl::Class(_)
                        | Decl::Interface(_)
                        | Decl::TypeAlias(_)
                        | Decl::Enum(_)
                        | Decl::Namespace(_)
                        | Decl::Import(_)
                        | Decl::Export(_) => None,
                    }
                }
                Decl::Variable(_)
                | Decl::Function(_)
                | Decl::Class(_)
                | Decl::Interface(_)
                | Decl::TypeAlias(_)
                | Decl::Enum(_)
                | Decl::Namespace(_)
                | Decl::Import(_)
                | Decl::Export(_) => None,
            }
        })
        .collect()
}

pub(in super::super) fn collect_extension_names(
    program: &Program,
    ast_arena: &AstArena,
    out: &mut FxHashSet<Arc<str>>,
    interner: &AtomInterner,
    annotation_types: &FxHashMap<AstId, vn_sem::types::Type>,
    table: &vn_sem::types::CheckerTyTable,
) {
    use vn_core::ast::ExtensionMember;
    for (ext, _) in top_level_extensions(program, ast_arena) {
        let Some(label) = extension_target_label(&ext.target, annotation_types, table, interner)
        else {
            continue;
        };
        for member in &ext.members {
            let name: Arc<str> = match member {
                ExtensionMember::Method(f) if f.modifiers.is_declare => continue,
                ExtensionMember::Method(f) => {
                    Arc::from(ExtensionKind::Method.mangled(&label, interner.resolve(f.id)))
                }
                ExtensionMember::Getter { key, .. } => {
                    Arc::from(ExtensionKind::Getter.mangled(&label, interner.resolve(*key)))
                }
                ExtensionMember::Setter { key, .. } => {
                    Arc::from(ExtensionKind::Setter.mangled(&label, interner.resolve(*key)))
                }
            };
            out.insert(name);
        }
    }
}

pub(in super::super) fn extension_target_label(
    target: &vn_core::ast::types::TypeNode,
    annotation_types: &FxHashMap<AstId, vn_sem::types::Type>,
    table: &vn_sem::types::CheckerTyTable,
    interner: &AtomInterner,
) -> Option<Arc<str>> {
    vn_sem::bind::extension_label(target.id, annotation_types, table, interner)
}

pub(in super::super) fn exported_extension_names(
    program: &Program,
    ast_arena: &AstArena,
    bind: &vn_sem::bind::BindResult,
) -> Vec<Arc<str>> {
    let mut out = Vec::new();
    for (ext, exported) in top_level_extensions(program, ast_arena) {
        if !exported {
            continue;
        }
        let Some(label) = extension_target_label(
            &ext.target,
            &bind.annotation_types,
            &bind.ty_table,
            &bind.interner,
        ) else {
            continue;
        };
        out.extend(
            vn_sem::bind::extension_names(ext, &label, &bind.interner)
                .into_iter()
                .map(|name| name.mangled)
                .filter(|mangled| !bind.extensions.forwarded.contains(mangled)),
        );
    }
    out
}

pub(in super::super) fn extension_imports(
    bind: &vn_sem::bind::BindResult,
    desugar: &vn_sem::output::Desugarings,
    declared: &FxHashSet<Arc<str>>,
) -> Vec<vn_tir::TirImport> {
    let mut used: Vec<Arc<str>> = desugar
        .extension_calls
        .values()
        .chain(desugar.extension_members.values())
        .chain(desugar.extension_bound.values())
        .chain(desugar.extension_set_members.values())
        .chain(desugar.operator_calls.values().flatten())
        .chain(desugar.compound_operator_calls.values().flatten())
        .filter(|name| !declared.contains(name.as_ref()))
        .cloned()
        .collect();
    used.sort();
    used.dedup();
    let mut by_origin: std::collections::BTreeMap<Arc<str>, Vec<Arc<str>>> =
        std::collections::BTreeMap::new();
    for name in used {
        let Some(origin) = bind
            .interner
            .get(name.as_ref())
            .and_then(|atom| bind.scopes.get(bind.global_scope).bindings.get(&atom))
            .and_then(|&id| bind.arena.get(id).origin_module)
            .and_then(|atom| {
                bind.interner
                    .try_resolve(atom)
                    .or_else(|| bind.ty_table.name(atom))
            })
        else {
            continue;
        };
        by_origin.entry(Arc::from(origin)).or_default().push(name);
    }
    by_origin
        .into_iter()
        .map(|(source, names)| vn_tir::TirImport {
            source,
            is_type_only: false,
            specs: names
                .into_iter()
                .map(|name| vn_tir::TirImportSpec {
                    local: name.clone(),
                    kind: vn_tir::TirImportKind::Named(name),
                    slot: None,
                    variants: Vec::new(),
                })
                .collect(),
        })
        .collect()
}

pub(super) fn member_signature(
    offset: u32,
    ctx: &ModuleCtx<'_>,
    types: &mut TyTable,
) -> Option<vn_tir::SigId> {
    let declared = ctx.declared_types.get(&offset)?;
    let vn_core::TypeKind::Fn(function) = declared.kind(ctx.checker_table) else {
        return None;
    };
    let function = ctx.checker_table.get_function(function);
    let (_receiver, params) = function.params.split_first()?;
    Some(super::super::ty::lower_signature(
        params,
        function.return_type,
        ctx.checker_table,
        ctx.interner,
        types,
        ctx.names,
    ))
}
