use super::*;

pub(super) fn emit_scoped_function(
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
