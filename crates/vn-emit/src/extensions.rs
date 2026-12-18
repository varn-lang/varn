use super::body::FnEmitter;
use super::body::ModuleCtx;
use super::free_functions::param_name;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use vn_core::ast::{AstArena, AstId, Decl, Program, StmtId, StmtKind};
use vn_core::extension_names::ExtensionKind;
use vn_core::AtomInterner;
use vn_sem::output::TypeEntry;
use vn_tir::{BackendTy, TirFunction, TyTable};

pub(super) fn top_level_extensions<'a>(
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

pub(super) fn collect_extension_names(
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

pub(super) fn extension_target_label(
    target: &vn_core::ast::types::TypeNode,
    annotation_types: &FxHashMap<AstId, vn_sem::types::Type>,
    table: &vn_sem::types::CheckerTyTable,
    interner: &AtomInterner,
) -> Option<Arc<str>> {
    vn_sem::bind::extension_label(target.id, annotation_types, table, interner)
}

pub(super) fn exported_extension_names(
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

pub(super) fn extension_imports(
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

pub(super) fn emit_extensions(
    program: &Program,
    ast_arena: &AstArena,
    ctx: &ModuleCtx<'_>,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    out: &mut Vec<TirFunction>,
) {
    use vn_core::ast::ExtensionMember;
    for (ext, _) in top_level_extensions(program, ast_arena) {
        let Some(label) = extension_target_label(
            &ext.target,
            ctx.annotation_types,
            ctx.checker_table,
            ctx.interner,
        ) else {
            continue;
        };
        types.open_params(
            vn_tir::ParamOwner::Extension(ext.range.start.offset),
            super::functions::param_names_of(&ext.type_params, ctx.interner),
        );
        super::functions::bound_params(types, &ext.type_params, ctx);
        let recv_ty = ctx
            .annotation_types
            .get(&ext.target.id)
            .map(|target| {
                super::ty::lower_type(target, ctx.checker_table, ctx.interner, types, ctx.names)
            })
            .unwrap_or_else(|| unreachable!("the checker resolves every extension target"));
        let this_cid = match recv_ty {
            BackendTy::Class(cid, _) => Some(cid),
            BackendTy::Unique(..)
            | BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Enum(..)
            | BackendTy::Record(_)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => None,
        };
        for member in &ext.members {
            if matches!(member, ExtensionMember::Method(f) if f.modifiers.is_declare) {
                continue;
            }
            let (mangled, params, body): (Arc<str>, Vec<Arc<str>>, StmtId) = match member {
                ExtensionMember::Method(f) => (
                    Arc::from(ExtensionKind::Method.mangled(&label, ctx.interner.resolve(f.id))),
                    f.params
                        .iter()
                        .map(|p| param_name(p, ctx.interner))
                        .collect(),
                    f.body,
                ),
                ExtensionMember::Getter { key, body, .. } => (
                    Arc::from(ExtensionKind::Getter.mangled(&label, ctx.interner.resolve(*key))),
                    vec![],
                    *body,
                ),
                ExtensionMember::Setter {
                    key, param, body, ..
                } => (
                    Arc::from(ExtensionKind::Setter.mangled(&label, ctx.interner.resolve(*key))),
                    vec![param_name(param, ctx.interner)],
                    *body,
                ),
            };
            let (is_async, is_generator, offset) = match member {
                ExtensionMember::Method(f) => (
                    f.modifiers.is_async,
                    f.modifiers.is_generator,
                    f.range.start.offset,
                ),
                ExtensionMember::Getter { range, .. } | ExtensionMember::Setter { range, .. } => {
                    (false, false, range.start.offset)
                }
            };
            let own_params: Option<(vn_core::Atom, &[vn_core::ast::TypeParam])> = match member {
                ExtensionMember::Method(f)
                    if !f.type_params.is_empty() || !ext.type_params.is_empty() =>
                {
                    Some((f.id, f.type_params.as_slice()))
                }
                ExtensionMember::Getter { key, .. } | ExtensionMember::Setter { key, .. }
                    if !ext.type_params.is_empty() =>
                {
                    Some((*key, &[]))
                }
                ExtensionMember::Method(_)
                | ExtensionMember::Getter { .. }
                | ExtensionMember::Setter { .. } => None,
            };
            if let Some((member_name, own)) = own_params {
                let mut names = super::functions::param_names_of(&ext.type_params, ctx.interner);
                names.extend(super::functions::param_names_of(own, ctx.interner));
                types.open_params(
                    vn_tir::ParamOwner::Member {
                        of: Arc::from(label.as_ref()),
                        name: Arc::from(ctx.interner.resolve(member_name)),
                    },
                    names,
                );
                super::functions::bound_params(types, &ext.type_params, ctx);
                super::functions::bound_params_from(types, own, ext.type_params.len(), ctx);
            }
            let recv_ty = if own_params.is_some() {
                ctx.annotation_types
                    .get(&ext.target.id)
                    .map(|target| {
                        super::ty::lower_type(
                            target,
                            ctx.checker_table,
                            ctx.interner,
                            types,
                            ctx.names,
                        )
                    })
                    .unwrap_or(recv_ty)
            } else {
                recv_ty
            };
            let sig = member_signature(offset, ctx, types)
                .unwrap_or_else(|| unreachable!("the checker types every extension member"));
            let mut signature = types
                .signature(sig)
                .expect("the member signature was interned")
                .clone();
            let mut params = params;
            let hidden = match member {
                ExtensionMember::Method(f) => vn_core::ast::decorators::takes_type_args_within(
                    f.into(),
                    !ext.type_params.is_empty(),
                    ast_arena,
                    ctx.interner,
                ),
                ExtensionMember::Getter { .. } | ExtensionMember::Setter { .. } => {
                    !ext.type_params.is_empty()
                }
            };
            let type_args_param = hidden.then(|| {
                let at = signature.params.len() as u32;
                signature
                    .params
                    .push(BackendTy::Dynamic(vn_tir::DynReason::Boxed));
                params.push(Arc::from(vn_core::TYPE_ARGS_BINDING));
                at
            });
            let sig = if hidden {
                types.intern_signature(signature.clone())
            } else {
                sig
            };
            let base = out.len() as u32 + 1;
            let mut mcls: Vec<TirFunction> = Vec::new();
            let scope_at = types.open_depth().saturating_sub(1);
            let (body_stmts, (locals, bindings)) = {
                let mut em =
                    FnEmitter::new(ast_arena, expr_table, types, *ctx, &mut mcls, base, params);
                em.type_scope = type_args_param.map(|param| (scope_at, param));
                em.expect_results(signature.return_ty, is_async, is_generator);
                if let Some(cid) = this_cid {
                    em = em.with_this(cid);
                } else {
                    em = em.with_this_value(recv_ty);
                }
                let mut b = match member {
                    ExtensionMember::Method(f) => {
                        em.destructure_params(&f.params, &signature.params)
                    }
                    ExtensionMember::Getter { .. } | ExtensionMember::Setter { .. } => Vec::new(),
                };
                b.extend(match &ast_arena.stmt(body).kind {
                    StmtKind::Block { stmts } => em.lower_block(stmts),
                    StmtKind::Empty
                    | StmtKind::Expr { .. }
                    | StmtKind::Decl(_)
                    | StmtKind::Error
                    | StmtKind::If { .. }
                    | StmtKind::While { .. }
                    | StmtKind::DoWhile { .. }
                    | StmtKind::For { .. }
                    | StmtKind::ForOf { .. }
                    | StmtKind::Return { .. }
                    | StmtKind::Break
                    | StmtKind::Continue
                    | StmtKind::Throw { .. }
                    | StmtKind::Try { .. }
                    | StmtKind::Using { .. } => em.lower_block(std::slice::from_ref(&body)),
                });
                (b, em.take_frame())
            };
            if own_params.is_some() {
                types.close_params();
            }
            out.push(TirFunction {
                name: mangled,
                sig,
                params: signature.params,
                return_ty: signature.return_ty,
                locals,
                bindings,
                body: body_stmts,
                has_this: true,
                this_class: this_cid,
                is_async,
                is_generator,
                has_rest: matches!(member, ExtensionMember::Method(f) if f.params.last().is_some_and(|p| p.is_rest)),
                force_inline: false,
                type_args_param,
                type_captures: Vec::new(),
                type_scopes: Vec::new(),
            });
            out.extend(mcls);
        }
        types.close_params();
    }
}

fn member_signature(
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
    Some(super::ty::lower_signature(
        params,
        function.return_type,
        ctx.checker_table,
        ctx.interner,
        types,
        ctx.names,
    ))
}
