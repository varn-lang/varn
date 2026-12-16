use super::body::ModuleCtx;
use super::class_members::emit_class_members;
use super::decl_classify::{class_decl, enum_decl, namespace_decl};
use super::functions::{emit_member_fn, lower_outer};
use super::namespaces::ns_nested_types;
use super::nested_types::TypeBody;
use super::ty::NameResolver;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::ast::{AstArena, AstId, Program, StmtKind};
use vn_sem::bind::BindResult;
use vn_sem::output::TypeEntry;
use vn_tir::{BackendTy, DynReason, Signature, TirFunction, TyTable};

pub(super) fn top_level_type_builds(program: &Program, ast_arena: &AstArena) -> u32 {
    let mut n = 0;
    for &stmt in &program.body {
        let StmtKind::Decl(d) = &ast_arena.stmt(stmt).kind else {
            continue;
        };
        if class_decl(d).is_some() || enum_decl(d).is_some() {
            n += 1;
        } else if let Some(ns) = namespace_decl(d) {
            n += ns_nested_types(ns).len() as u32;
        }
    }
    n
}
pub(super) fn build_class_defs(
    program: &Program,
    ast_arena: &AstArena,
    bind: &BindResult,
    ctx: &ModuleCtx<'_>,
    expr_table: &FxHashMap<AstId, vn_sem::output::TypeEntry>,
    types: &mut TyTable,
    functions: &mut Vec<TirFunction>,
    nested: &super::nested_types::NestedTypes,
    first_nested_ordinal: u32,
) -> Vec<vn_tir::TirClassDef> {
    use super::enums::emit_enum;
    let mut class_defs: Vec<vn_tir::TirClassDef> = Vec::new();
    let emit_type = |body: TypeBody<'_>,
                     class_defs: &mut Vec<vn_tir::TirClassDef>,
                     functions: &mut Vec<TirFunction>,
                     types: &mut TyTable| match body {
        TypeBody::Class(class) => class_defs.push(emit_class(
            class, ast_arena, bind, ctx, expr_table, types, functions,
        )),
        TypeBody::Enum(en) => {
            class_defs.push(emit_enum(
                en, ast_arena, ctx, bind, expr_table, types, functions,
            ));
        }
    };
    for &stmt in &program.body {
        let StmtKind::Decl(decl) = &ast_arena.stmt(stmt).kind else {
            continue;
        };
        if let Some(body) = TypeBody::of(decl) {
            emit_type(body, &mut class_defs, functions, types);
        } else if let Some(ns) = namespace_decl(decl) {
            for body in ns_nested_types(ns).into_iter().filter_map(TypeBody::of) {
                emit_type(body, &mut class_defs, functions, types);
            }
        }
    }
    debug_assert_eq!(class_defs.len() as u32, first_nested_ordinal);
    let mut emitted = 0;
    loop {
        let met = nested.met(ast_arena);
        if emitted == met.len() {
            break;
        }
        let total = met.len();
        for body in met.into_iter().skip(emitted) {
            emit_type(body, &mut class_defs, functions, types);
        }
        emitted = total;
    }
    class_defs
}
pub(super) fn emit_class(
    class: &vn_core::ast::ClassDecl,
    ast_arena: &AstArena,
    bind: &BindResult,
    ctx: &ModuleCtx<'_>,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    out: &mut Vec<TirFunction>,
) -> vn_tir::TirClassDef {
    types.open_params(
        vn_tir::ParamOwner::Type(ctx.class_name(class)),
        super::functions::param_names_of(&class.type_params, ctx.interner),
    );
    super::functions::bound_params(types, &class.type_params, ctx);
    let def = emit_class_in_scope(class, ast_arena, bind, ctx, expr_table, types, out);
    types.close_params();
    def
}

fn emit_class_in_scope(
    class: &vn_core::ast::ClassDecl,
    ast_arena: &AstArena,
    bind: &BindResult,
    ctx: &ModuleCtx<'_>,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    out: &mut Vec<TirFunction>,
) -> vn_tir::TirClassDef {
    let class_name = ctx.class_name(class);
    let class_id = ctx.names.class_id(&class_name);

    let mut def = vn_tir::TirClassDef {
        name: class_name.clone(),
        class_id,
        ..Default::default()
    };

    if let Some(sup) = class.super_class {
        if let vn_core::ast::ExprKind::Identifier { name } = &ast_arena.expr(sup).kind {
            def.parent = crate::namespace_scope::scoped_lookup(
                class_name.rsplit_once("::").map(|(outer, _)| outer),
                ctx.interner.resolve(*name),
                |key| ctx.names.class_id(key),
            );
        }
        let (pre, x) = lower_outer(
            sup,
            ast_arena,
            ctx,
            expr_table,
            types,
            out,
            out.len() as u32,
            None,
            class_name.rsplit_once("::").map(|(outer, _)| outer),
        );
        def.prelude.extend(pre);
        def.super_class = Some(x);
    }
    for deco in &class.decorators {
        if vn_core::ast::decorators::is_builtin(ast_arena, ctx.interner, deco) {
            continue;
        }
        let (pre, x) = lower_outer(
            deco.expression,
            ast_arena,
            ctx,
            expr_table,
            types,
            out,
            out.len() as u32,
            class_id,
            None,
        );
        def.prelude.extend(pre);
        def.decorators.push(x);
    }

    let field_defaults = {
        let mut stmts = Vec::new();
        let base = out.len() as u32;
        let mut cls: Vec<TirFunction> = Vec::new();
        let mut em =
            super::body::FnEmitter::new(ast_arena, expr_table, types, *ctx, &mut cls, base, vec![]);
        if let Some(cid) = class_id {
            em = em.with_this(cid);
        }
        for member in &class.body {
            if let vn_core::ast::ClassMember::Property {
                key,
                init: Some(init),
                modifiers,
                ..
            } = member
            {
                if modifiers.is_static {
                    continue;
                }
                let value = em.lower_expression(*init);
                stmts.append(&mut em.take_pending());
                stmts.push(em.this_field_assign(Arc::from(ctx.interner.resolve(*key)), value));
            }
        }
        drop(em);
        out.extend(cls);
        stmts
    };

    emit_class_members(
        class,
        &class_name,
        class_id,
        &mut def,
        ast_arena,
        bind,
        ctx,
        expr_table,
        types,
        out,
    );

    let has_ctor = def
        .methods
        .iter()
        .any(|m| m.key.as_ref() == vn_core::TokenKind::Constructor.as_str());

    if has_ctor {
        if !field_defaults.is_empty()
            && let Some(ctor) = def
                .methods
                .iter()
                .find(|m| m.key.as_ref() == vn_core::TokenKind::Constructor.as_str())
        {
            let body = &mut out[ctor.func.0 as usize].body;
            let after_super = body
                .iter()
                .position(|stmt| {
                    matches!(
                        stmt,
                        vn_tir::TirStmt::Expr(vn_tir::TirExpr {
                            kind: vn_tir::TirExprKind::SuperCall { .. },
                            ..
                        })
                    )
                })
                .map_or(0, |at| at + 1);
            let tail = body.split_off(after_super);
            body.extend(field_defaults);
            body.extend(tail);
        }
    } else if !field_defaults.is_empty() {
        let forwards = class.super_class.is_some();
        let inherited = def
            .parent
            .and_then(|parent| crate::tables::inherited_constructor(ctx.classes, parent))
            .and_then(|parent_sig| types.signature(parent_sig).cloned());
        let (forward_tys, forward_rest) = match &inherited {
            Some(parent_sig) => (parent_sig.params.clone(), parent_sig.has_rest),
            None => {
                let host = types.intern(BackendTy::Dynamic(DynReason::HostBoundary));
                (vec![BackendTy::Array(host)], true)
            }
        };
        let sig = types.intern_signature(Signature {
            params: if forwards {
                forward_tys.clone()
            } else {
                vec![]
            },
            return_ty: BackendTy::Void,
            has_rest: forwards && forward_rest,
        });
        let id = emit_member_fn(
            Arc::from(format!("{class_name}.constructor")),
            &[],
            None,
            ast_arena,
            false,
            false,
            class_id,
            None,
            sig,
            false,
            ctx,
            expr_table,
            types,
            out,
        );
        out[id.0 as usize].has_rest = forwards && forward_rest;
        let body = &mut out[id.0 as usize].body;
        let mut new = Vec::new();
        if class.super_class.is_some() {
            let args = if forwards {
                let last = forward_tys.len().saturating_sub(1);
                forward_tys
                    .iter()
                    .enumerate()
                    .map(|(i, ty)| {
                        let param = vn_tir::TirExpr {
                            kind: vn_tir::TirExprKind::Var,
                            ty: *ty,
                            res: vn_tir::Resolution::Param(i as u32),
                            span: vn_tir::Span::EMPTY,
                        };
                        if forward_rest && i == last {
                            vn_tir::TirArg::Spread(param)
                        } else {
                            vn_tir::TirArg::Expr(param)
                        }
                    })
                    .collect()
            } else {
                vec![]
            };
            new.push(vn_tir::TirStmt::Expr(vn_tir::TirExpr {
                kind: vn_tir::TirExprKind::SuperCall { args },
                ty: BackendTy::Void,
                res: vn_tir::Resolution::None,
                span: vn_tir::Span::EMPTY,
            }));
        }
        new.extend(field_defaults);
        new.extend(std::mem::take(body));
        *body = new;
        def.methods.push(vn_tir::TirClassMember {
            key: Arc::from(vn_core::TokenKind::Constructor.as_str()),
            func: id,
            is_static: false,
            is_private: false,
            decorators: vec![],
        });
    }

    def
}
