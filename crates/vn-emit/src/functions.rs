use super::body::FnEmitter;
use super::body::ModuleCtx;
use super::tables;
use super::ty::lower_type;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::ast::{AstArena, AstId, ExprId, FunctionDecl, Param, Pattern, StmtId, StmtKind};
use vn_core::TypeKind;
use vn_sem::bind::BindResult;
use vn_sem::output::TypeEntry;
use vn_tir::{BackendTy, DynReason, SigId, Signature, TirExpr, TirFunction, TirStmt, TyTable};

use super::free_functions::param_name;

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
    decorators: &[vn_core::ast::Decorator],
    ctx: &ModuleCtx<'_>,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    signatures: &mut Vec<Signature>,
    out: &mut Vec<TirFunction>,
) -> vn_tir::FnId {
    let sig_snapshot = signatures[sig.0 as usize].clone();
    let param_names: Vec<Arc<str>> = params.iter().map(|p| param_name(p, ctx.interner)).collect();
    let fn_id = vn_tir::FnId(out.len() as u32);
    let base = out.len() as u32 + 1;
    let mut mcls: Vec<TirFunction> = Vec::new();
    let (body_stmts, (locals, bindings)) = {
        let mut em = FnEmitter::new(
            ast_arena,
            expr_table,
            types,
            *ctx,
            signatures,
            &mut mcls,
            base,
            param_names,
        );
        em.expect_results(sig_snapshot.return_ty, is_async, is_generator);
        if let Some(cid) = this_class {
            em = em.with_this(cid);
        }
        if let Some(eid) = this_enum {
            em = em.with_this_enum(eid);
        }
        let mut b = em.destructure_params(params, &sig_snapshot.params);
        for (i, p) in params.iter().enumerate() {
            if (p.modifiers.visibility.is_some() || p.modifiers.is_readonly)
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
                | StmtKind::ForIn { .. }
                | StmtKind::Return { .. }
                | StmtKind::Break { .. }
                | StmtKind::Continue { .. }
                | StmtKind::Throw { .. }
                | StmtKind::Try { .. }
                | StmtKind::Using { .. }
                | StmtKind::Labeled { .. }
                | StmtKind::Debugger => em.lower_block(std::slice::from_ref(&id)),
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
        required_caps: vn_core::ast::decorators::capability_domains(
            ast_arena,
            ctx.interner,
            decorators,
        )
        .into_iter()
        .map(|d| Arc::from(d.as_str()))
        .collect(),
    });
    out.extend(mcls);
    fn_id
}

pub(super) fn fresh_sig(signatures: &mut Vec<Signature>, arity: usize) -> SigId {
    let id = SigId(signatures.len() as u32);
    signatures.push(Signature {
        params: vec![BackendTy::Dynamic(DynReason::Unrecorded); arity],
        return_ty: BackendTy::Dynamic(DynReason::Unrecorded),
        has_rest: false,
    });
    id
}

pub(super) fn lower_outer(
    e: ExprId,
    ast_arena: &AstArena,
    ctx: &ModuleCtx<'_>,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    signatures: &mut Vec<Signature>,
    closures: &mut Vec<TirFunction>,
    base: u32,
    this_class: Option<vn_tir::ClassId>,
    namespace: Option<&str>,
) -> (Vec<TirStmt>, TirExpr) {
    let mut em = FnEmitter::new(
        ast_arena,
        expr_table,
        types,
        *ctx,
        signatures,
        closures,
        base,
        vec![],
    );
    if let Some(cid) = this_class {
        em = em.with_this(cid);
    }
    if let Some(namespace) = namespace {
        em.namespace = Some(Arc::from(namespace));
    }
    em.lower_outer_expr(e)
}
pub(super) fn static_method_sig(
    bind: &BindResult,
    class_name: &str,
    key: &str,
    ctx: &ModuleCtx<'_>,
    types: &mut TyTable,
    signatures: &mut Vec<Signature>,
) -> Option<SigId> {
    let members = &bind.type_members.classes.get(class_name)?.members;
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
        signatures,
    ))
}
pub(super) fn emit_function(
    f: &FunctionDecl,
    ns: Option<&str>,
    ast_arena: &AstArena,
    bind: &BindResult,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    ctx: &ModuleCtx<'_>,
    signatures: &mut Vec<Signature>,
    closures: &mut Vec<TirFunction>,
    closure_base: u32,
) -> TirFunction {
    let fn_name_str = ctx.interner.resolve(f.id);
    let sym_ty = bind
        .global_symbols()
        .find(|s| s.name == f.id)
        .and_then(|s| s.ty);
    let fn_ty: Option<vn_sem::types::Type> = match ns {
        Some(ns) => bind
            .members_local(
                vn_sem::types::DeclKind::Namespace,
                ns.rsplit("::").next().unwrap_or(ns),
            )
            .and_then(|members| {
                members
                    .iter()
                    .filter(|m| {
                        m.kind == vn_sem::types::ClassMemberKind::Function
                            && m.name.as_ref() == fn_name_str
                    })
                    .find_map(|m| {
                        matches!(m.ty.kind(ctx.checker_table), TypeKind::Fn(_)).then(|| m.ty)
                    })
            }),
        None => sym_ty.filter(|t| matches!(t.kind(ctx.checker_table), TypeKind::Fn(_))),
    };

    let arity = f.params.len();
    let mut param_tys = vec![BackendTy::Dynamic(DynReason::Unrecorded); arity];
    let mut return_ty = BackendTy::Dynamic(DynReason::Unrecorded);
    if let Some(TypeKind::Fn(fn_id)) = fn_ty.as_ref().map(|t| t.kind(ctx.checker_table)) {
        let ft = ctx.checker_table.get_function(fn_id);
        for (i, p) in ft.params.iter().take(arity).enumerate() {
            let inner = lower_type(
                &vn_sem::types::Type::resolved(p.ty),
                ctx.checker_table,
                ctx.interner,
                types,
                ctx.names,
            );
            param_tys[i] = match inner {
                BackendTy::Dynamic(_) | BackendTy::Nullable(_) => inner,
                _ if p.optional => BackendTy::Nullable(types.intern(inner)),
                BackendTy::Literal(_)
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
                | BackendTy::Tuple(_)
                | BackendTy::Class(_)
                | BackendTy::Enum(_)
                | BackendTy::Fn(_)
                | BackendTy::Void
                | BackendTy::Never => inner,
            };
        }
        return_ty = if ns.is_some() && f.return_type.is_none() {
            BackendTy::Dynamic(DynReason::Unrecorded)
        } else {
            lower_type(
                &vn_sem::types::Type::resolved(ft.return_type),
                ctx.checker_table,
                ctx.interner,
                types,
                ctx.names,
            )
        };
    }

    let sig = SigId(signatures.len() as u32);
    signatures.push(Signature {
        params: param_tys.clone(),
        return_ty,
        has_rest: f.params.last().is_some_and(|p| p.is_rest),
    });

    let param_names: Vec<Arc<str>> = f
        .params
        .iter()
        .map(|p| param_name(p, ctx.interner))
        .collect();
    let (body, (locals, bindings)) = {
        let mut em = FnEmitter::new(
            ast_arena,
            expr_table,
            types,
            *ctx,
            signatures,
            closures,
            closure_base,
            param_names,
        );
        em.namespace = ns.map(Arc::from);
        em.expect_results(return_ty, f.modifiers.is_async, f.modifiers.is_generator);
        let mut b = em.destructure_params(&f.params, &param_tys);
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
            | StmtKind::ForIn { .. }
            | StmtKind::Return { .. }
            | StmtKind::Break { .. }
            | StmtKind::Continue { .. }
            | StmtKind::Throw { .. }
            | StmtKind::Try { .. }
            | StmtKind::Using { .. }
            | StmtKind::Labeled { .. }
            | StmtKind::Debugger => em.lower_block(std::slice::from_ref(&f.body)),
        });
        (b, em.take_frame())
    };

    TirFunction {
        name: crate::namespaces::scoped_name(ns, fn_name_str),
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
        required_caps: vn_core::ast::decorators::capability_domains(
            ast_arena,
            ctx.interner,
            &f.decorators,
        )
        .into_iter()
        .map(|d| Arc::from(d.as_str()))
        .collect(),
    }
}
