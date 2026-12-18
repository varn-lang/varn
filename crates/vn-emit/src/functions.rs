use super::body::FnEmitter;
use super::body::ModuleCtx;
use super::tables;
use super::ty::lower_type;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::ast::{AstArena, AstId, ExprId, FunctionDecl, Param, Pattern, StmtId, StmtKind};
use vn_core::TypeKind;
use vn_sem::output::TypeEntry;
use vn_tir::{BackendTy, SigId, Signature, TirExpr, TirFunction, TirStmt, TyTable};

use super::free_functions::param_name;

pub(crate) fn param_names_of(
    type_params: &[vn_core::ast::TypeParam],
    interner: &vn_core::AtomInterner,
) -> Vec<Arc<str>> {
    type_params
        .iter()
        .map(|p| Arc::from(interner.resolve(p.name)))
        .collect()
}

pub(crate) fn bound_params(
    types: &mut TyTable,
    type_params: &[vn_core::ast::TypeParam],
    ctx: &ModuleCtx<'_>,
) {
    bound_params_from(types, type_params, 0, ctx);
}

pub(crate) fn bound_params_from(
    types: &mut TyTable,
    type_params: &[vn_core::ast::TypeParam],
    first: usize,
    ctx: &ModuleCtx<'_>,
) {
    for (index, param) in type_params.iter().enumerate() {
        let index = first + index;
        let Some(constraint) = &param.constraint else {
            continue;
        };
        let Some(resolved) = ctx.annotation_types.get(&constraint.id) else {
            continue;
        };
        let bound = lower_type(resolved, ctx.checker_table, ctx.interner, types, ctx.names);
        types.bound_open_param(index, bound);
    }
}

pub(super) fn emit_member_fn(
    display_name: Arc<str>,
    params: &[Param],
    body: Option<StmtId>,
    ast_arena: &AstArena,
    is_async: bool,
    is_generator: bool,
    this_class: Option<vn_tir::ClassId>,
    this_enum: Option<vn_tir::EnumId>,
    sig: SigId,
    takes_type_args: bool,
    ctx: &ModuleCtx<'_>,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    out: &mut Vec<TirFunction>,
) -> vn_tir::FnId {
    let mut sig_snapshot = types
        .signature(sig)
        .expect("the member signature was interned")
        .clone();
    let mut param_names: Vec<Arc<str>> =
        params.iter().map(|p| param_name(p, ctx.interner)).collect();
    let type_args_param = takes_type_args.then(|| {
        sig_snapshot
            .params
            .push(BackendTy::Dynamic(vn_tir::DynReason::Boxed));
        param_names.push(Arc::from(vn_core::TYPE_ARGS_BINDING));
        params.len() as u32
    });
    let sig = types.intern_signature(sig_snapshot.clone());
    let scope_at = types.open_depth().saturating_sub(1);
    let fn_id = vn_tir::FnId(out.len() as u32);
    let base = out.len() as u32 + 1;
    let mut mcls: Vec<TirFunction> = Vec::new();
    let (body_stmts, (locals, bindings)) = {
        let mut em = FnEmitter::new(
            ast_arena,
            expr_table,
            types,
            *ctx,
            &mut mcls,
            base,
            param_names,
        );
        em.type_scope = type_args_param.map(|param| (scope_at, param));
        em.expect_results(sig_snapshot.return_ty, is_async, is_generator);
        if let Some(cid) = this_class {
            em = em.with_this(cid);
        }
        if let Some(eid) = this_enum {
            em = em.with_this_enum(eid);
        }
        let mut b = em.destructure_params(params, &sig_snapshot.params);
        for (i, p) in params.iter().enumerate() {
            if p.modifiers.is_field
                && let Pattern::Identifier { name, .. } = &p.pattern
            {
                b.push(em.this_param_field_assign(
                    Arc::from(ctx.interner.resolve(*name)),
                    i as u32,
                    sig_snapshot.params[i],
                ));
            }
        }
        b.extend(match body {
            Some(id) => match &ast_arena.stmt(id).kind {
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
                | StmtKind::Using { .. } => em.lower_block(std::slice::from_ref(&id)),
            },
            None => em.lower_block(&[]),
        });
        (b, em.take_frame())
    };
    out.push(TirFunction {
        name: display_name,
        sig,
        params: sig_snapshot.params,
        return_ty: sig_snapshot.return_ty,
        locals,
        bindings,
        body: body_stmts,
        has_this: this_class.is_some() || this_enum.is_some(),
        this_class,
        is_async,
        is_generator,
        has_rest: params.last().is_some_and(|p| p.is_rest),
        force_inline: false,
        type_args_param,
        type_captures: Vec::new(),
        type_scopes: Vec::new(),
    });
    out.extend(mcls);
    fn_id
}

pub(super) fn lower_outer(
    e: ExprId,
    ast_arena: &AstArena,
    ctx: &ModuleCtx<'_>,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    closures: &mut Vec<TirFunction>,
    this_class: Option<vn_tir::ClassId>,
    namespace: Option<&str>,
) -> (Vec<TirStmt>, TirExpr) {
    let mut em = FnEmitter::new(ast_arena, expr_table, types, *ctx, closures, 0, vec![]);
    if let Some(cid) = this_class {
        em = em.with_this(cid);
    }
    if let Some(namespace) = namespace {
        em.namespace = Some(Arc::from(namespace));
    }
    em.lower_outer_expr(e)
}
pub(super) fn static_method_sig(
    members: &[vn_sem::types::ClassMemberInfo],
    key: &str,
    ctx: &ModuleCtx<'_>,
    types: &mut TyTable,
) -> Option<SigId> {
    let ty = members
        .iter()
        .filter(|m| {
            m.is_static
                && m.name.as_ref() == key
                && matches!(
                    m.kind,
                    vn_sem::types::ClassMemberKind::Method
                        | vn_sem::types::ClassMemberKind::Function
                )
        })
        .find_map(|m| matches!(m.ty.kind(ctx.checker_table), TypeKind::Fn(_)).then(|| m.ty))?;
    Some(tables::intern_signature(
        &ty,
        ctx.checker_table,
        ctx.interner,
        types,
        ctx.names,
    ))
}
pub(super) fn static_accessor_sig(
    members: &[vn_sem::types::ClassMemberInfo],
    key: &str,
    accessor: vn_core::AccessorKind,
    ctx: &ModuleCtx<'_>,
    types: &mut TyTable,
) -> Option<SigId> {
    let member = members.iter().find(|m| {
        m.is_static
            && m.name.as_ref() == key
            && match m.kind {
                vn_sem::types::ClassMemberKind::Getter => accessor == vn_core::AccessorKind::Get,
                vn_sem::types::ClassMemberKind::Setter => accessor == vn_core::AccessorKind::Set,
                vn_sem::types::ClassMemberKind::Method
                | vn_sem::types::ClassMemberKind::Function
                | vn_sem::types::ClassMemberKind::Constructor
                | vn_sem::types::ClassMemberKind::Property
                | vn_sem::types::ClassMemberKind::Variable
                | vn_sem::types::ClassMemberKind::Type(_) => false,
            }
    })?;
    Some(tables::accessor_signature(
        accessor,
        &member.ty,
        ctx.checker_table,
        ctx.interner,
        types,
        ctx.names,
    ))
}
pub(super) fn emit_function(
    f: &FunctionDecl,
    ns: Option<&str>,
    ast_arena: &AstArena,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    ctx: &ModuleCtx<'_>,
    closures: &mut Vec<TirFunction>,
    closure_base: u32,
) -> TirFunction {
    types.open_params(
        vn_tir::ParamOwner::Function(crate::namespaces::scoped_name(
            ns,
            ctx.interner.resolve(f.id),
        )),
        param_names_of(&f.type_params, ctx.interner),
    );
    bound_params(types, &f.type_params, ctx);
    let function = emit_scoped_function(
        f,
        ns,
        ast_arena,
        expr_table,
        types,
        ctx,
        closures,
        closure_base,
    );
    types.close_params();
    function
}

fn emit_scoped_function(
    f: &FunctionDecl,
    ns: Option<&str>,
    ast_arena: &AstArena,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    ctx: &ModuleCtx<'_>,
    closures: &mut Vec<TirFunction>,
    closure_base: u32,
) -> TirFunction {
    let fn_ty = ctx
        .declared_types
        .get(&f.id_offset)
        .copied()
        .filter(|t| matches!(t.kind(ctx.checker_table), TypeKind::Fn(_)));
    let arity = f.params.len();
    let Some(TypeKind::Fn(fn_id)) = fn_ty.as_ref().map(|t| t.kind(ctx.checker_table)) else {
        unreachable!("the checker types every function declaration")
    };
    let mut param_tys = Vec::with_capacity(arity);
    let (param_tys, return_ty) = {
        let ft = ctx.checker_table.get_function(fn_id);
        for p in ft.params.iter().take(arity) {
            let inner = lower_type(
                &vn_sem::types::Type::resolved(p.ty),
                ctx.checker_table,
                ctx.interner,
                types,
                ctx.names,
            );
            param_tys.push(match inner {
                BackendTy::Dynamic(_) | BackendTy::Nullable(_) => inner,
                _ if p.optional => BackendTy::Nullable(types.intern(inner)),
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
                | BackendTy::Class(..)
                | BackendTy::Record(_)
                | BackendTy::Enum(..)
                | BackendTy::Fn(_)
                | BackendTy::Void
                | BackendTy::Never => inner,
            });
        }
        assert_eq!(
            param_tys.len(),
            arity,
            "a function type lists every declared parameter"
        );
        let return_ty = lower_type(
            &vn_sem::types::Type::resolved(ft.return_type),
            ctx.checker_table,
            ctx.interner,
            types,
            ctx.names,
        );
        (param_tys, return_ty)
    };

    let hidden = vn_core::ast::decorators::takes_type_args(f.into(), ast_arena, ctx.interner);
    let mut param_tys = param_tys;
    let mut param_names: Vec<Arc<str>> = f
        .params
        .iter()
        .map(|p| param_name(p, ctx.interner))
        .collect();
    let type_args_param = hidden.then(|| {
        param_tys.push(BackendTy::Dynamic(vn_tir::DynReason::Boxed));
        param_names.push(Arc::from(vn_core::TYPE_ARGS_BINDING));
        arity as u32
    });
    let sig = types.intern_signature(Signature {
        params: param_tys.clone(),
        return_ty,
        has_rest: f.params.last().is_some_and(|p| p.is_rest),
    });
    let scope_at = types.open_depth().saturating_sub(1);
    let (body, (locals, bindings)) = {
        let mut em = FnEmitter::new(
            ast_arena,
            expr_table,
            types,
            *ctx,
            closures,
            closure_base,
            param_names,
        );
        em.type_scope = type_args_param.map(|param| (scope_at, param));
        em.namespace = ns.map(Arc::from);
        em.expect_results(return_ty, f.modifiers.is_async, f.modifiers.is_generator);
        let runs_in_worker = ns.is_none()
            && vn_core::ast::decorators::match_builtin(ast_arena, ctx.interner, &f.decorators)
                .into_iter()
                .any(|m| {
                    matches!(
                        m.result,
                        Some(Ok(vn_core::ast::decorators::BuiltinDecorator::Parallel))
                    )
                });
        let mut b: Vec<TirStmt> = runs_in_worker
            .then(|| {
                em.parallel_entry_guard(ctx.interner.resolve(f.id), sig, &param_tys, return_ty)
            })
            .flatten()
            .into_iter()
            .collect();
        b.extend(em.destructure_params(&f.params, &param_tys));
        b.extend(match &ast_arena.stmt(f.body).kind {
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
            | StmtKind::Using { .. } => em.lower_block(std::slice::from_ref(&f.body)),
        });
        (b, em.take_frame())
    };

    TirFunction {
        name: crate::namespaces::scoped_name(ns, ctx.interner.resolve(f.id)),
        sig,
        params: param_tys,
        return_ty,
        locals,
        bindings,
        body,
        has_this: false,
        this_class: None,
        is_async: f.modifiers.is_async,
        is_generator: f.modifiers.is_generator,
        has_rest: f.params.last().is_some_and(|p| p.is_rest),
        force_inline: vn_core::ast::decorators::match_builtin(
            ast_arena,
            ctx.interner,
            &f.decorators,
        )
        .into_iter()
        .any(|m| {
            matches!(
                m.result,
                Some(Ok(vn_core::ast::decorators::BuiltinDecorator::Inline))
            )
        }),
        type_args_param,
        type_captures: Vec::new(),
        type_scopes: Vec::new(),
    }
}
