use super::body::ModuleCtx;
use super::enum_sigs::{accessor_sig, enum_member_sig, method_sig, EnumScope};
use super::functions::{emit_member_fn, lower_outer};
use super::ty::NameResolver;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::ast::{AstArena, AstId};
use vn_sem::output::TypeEntry;
use vn_tir::{BackendTy, TirFunction, TyTable};
pub(super) fn emit_enum(
    en: &vn_core::ast::EnumDecl,
    ast_arena: &AstArena,
    ctx: &ModuleCtx<'_>,
    bind: &vn_sem::bind::BindResult,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    out: &mut Vec<TirFunction>,
) -> vn_tir::TirClassDef {
    types.open_params(
        vn_tir::ParamOwner::Type(crate::namespace_scope::declared_name(
            ctx.type_names,
            en.ast_id,
            ctx.interner.resolve(en.id),
        )),
        super::functions::param_names_of(&en.type_params, ctx.interner),
    );
    super::functions::bound_params(types, &en.type_params, ctx);
    let def = emit_enum_in_scope(en, ast_arena, ctx, bind, expr_table, types, out);
    types.close_params();
    def
}

fn emit_enum_in_scope(
    en: &vn_core::ast::EnumDecl,
    ast_arena: &AstArena,
    ctx: &ModuleCtx<'_>,
    bind: &vn_sem::bind::BindResult,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    out: &mut Vec<TirFunction>,
) -> vn_tir::TirClassDef {
    use vn_core::ast::ClassMember;
    let name: Arc<str> = crate::namespace_scope::declared_name(
        ctx.type_names,
        en.ast_id,
        ctx.interner.resolve(en.id),
    );
    let enum_id = ctx.names.enum_id(&name);
    let mut def = vn_tir::TirClassDef {
        name: name.clone(),
        enum_id,
        ..Default::default()
    };

    let shared_fields: Vec<&str> = en
        .body
        .iter()
        .filter_map(|member| match member {
            ClassMember::Property { key, modifiers, .. } if !modifiers.is_static => {
                Some(ctx.interner.resolve(*key))
            }
            ClassMember::Property { .. }
            | ClassMember::Constructor { .. }
            | ClassMember::Method { .. }
            | ClassMember::Getter { .. }
            | ClassMember::Setter { .. }
            | ClassMember::Field { .. } => None,
        })
        .collect();
    let info = enum_id.and_then(|id| ctx.enums.get(id.0 as usize));
    for (position, m) in en.members.iter().enumerate() {
        let member_name = ctx.interner.resolve(m.id);
        let tag = info
            .and_then(|info| {
                info.variants
                    .iter()
                    .find(|v| v.name.as_ref() == member_name)
            })
            .map_or(position as i64, |variant| variant.tag);
        let fields: Vec<Arc<str>> = shared_fields
            .iter()
            .copied()
            .chain(
                m.payload_fields
                    .iter()
                    .map(|f| ctx.interner.resolve(f.name)),
            )
            .map(Arc::from)
            .collect();
        let arity = en.body.iter().find_map(|member| match member {
            ClassMember::Constructor { params, .. } => Some(params.len()),
            ClassMember::Method { .. }
            | ClassMember::Property { .. }
            | ClassMember::Field { .. }
            | ClassMember::Getter { .. }
            | ClassMember::Setter { .. } => None,
        });
        let mut const_args = Vec::new();
        let values = m
            .args
            .iter()
            .copied()
            .chain(m.payload_fields.iter().filter_map(|f| f.init));
        for init in values {
            let (pre, x) = lower_outer(
                init,
                ast_arena,
                ctx,
                expr_table,
                types,
                out,
                None,
                name.rsplit_once("::").map(|(outer, _)| outer),
            );
            def.prelude.extend(pre);
            const_args.push(x);
        }
        let const_args = match arity {
            Some(arity) => {
                let omitted = BackendTy::Dynamic(vn_tir::DynReason::Boxed);
                const_args.resize_with(arity.max(const_args.len()), || vn_tir::TirExpr {
                    kind: vn_tir::TirExprKind::NullLit,
                    ty: omitted,
                    res: vn_tir::Resolution::None,
                    span: vn_tir::Span::EMPTY,
                });
                Some(const_args)
            }
            None => (!const_args.is_empty()).then_some(const_args),
        };
        def.variants.push(vn_tir::TirVariantDef {
            name: Arc::from(member_name),
            tag,
            fields,
            const_args,
        });
    }

    let this_cid = ctx.names.class_id(&name);
    for member in &en.body {
        match member {
            ClassMember::Method {
                key,
                type_params,
                params,
                body: Some(body),
                modifiers,
                decorators,
                ..
            } => {
                let key_str = ctx.interner.resolve(*key);
                types.open_params(
                    vn_tir::ParamOwner::Member {
                        of: name.clone(),
                        name: Arc::from(key_str),
                    },
                    super::functions::param_names_of(type_params, ctx.interner),
                );
                super::functions::bound_params(types, type_params, ctx);
                let sig = method_sig(
                    &EnumScope {
                        ctx,
                        bind,
                        name: &name,
                        enum_id,
                    },
                    key_str,
                    modifiers.is_static,
                    types,
                );
                let takes_type_args = info.is_some_and(|info| {
                    if modifiers.is_static {
                        info.statics
                            .iter()
                            .any(|s| s.name.as_ref() == key_str && s.takes_type_args)
                    } else {
                        info.members
                            .iter()
                            .any(|m| m.name.as_ref() == key_str && m.takes_type_args)
                    }
                });
                let id = emit_member_fn(
                    Arc::from(format!("{name}.{key_str}")),
                    params,
                    Some(*body),
                    ast_arena,
                    modifiers.is_async,
                    modifiers.is_generator,
                    (!modifiers.is_static).then_some(()).and(this_cid),
                    (!modifiers.is_static).then_some(()).and(enum_id),
                    sig,
                    takes_type_args,
                    ctx,
                    expr_table,
                    types,
                    out,
                );
                types.close_params();
                def.methods.push(vn_tir::TirClassMember {
                    key: Arc::from(key_str),
                    func: id,
                    is_static: modifiers.is_static,
                    is_private: false,
                    decorators: super::decorators::lower_decorator_exprs(
                        decorators,
                        ast_arena,
                        ctx,
                        expr_table,
                        types,
                        out,
                        &mut def.prelude,
                        None,
                    ),
                });
            }
            ClassMember::Constructor {
                params,
                body,
                decorators,
                ..
            } => {
                let sig = enum_member_sig(ctx, enum_id, vn_core::TokenKind::Constructor.as_str());
                let id = emit_member_fn(
                    Arc::from(format!("{name}.constructor")),
                    params,
                    Some(*body),
                    ast_arena,
                    false,
                    false,
                    this_cid,
                    enum_id,
                    sig,
                    false,
                    ctx,
                    expr_table,
                    types,
                    out,
                );
                def.methods.push(vn_tir::TirClassMember {
                    key: Arc::from(vn_core::TokenKind::Constructor.as_str()),
                    func: id,
                    is_static: false,
                    is_private: false,
                    decorators: super::decorators::lower_decorator_exprs(
                        decorators,
                        ast_arena,
                        ctx,
                        expr_table,
                        types,
                        out,
                        &mut def.prelude,
                        None,
                    ),
                });
            }
            ClassMember::Getter {
                key,
                body: Some(body),
                modifiers,
                decorators,
                ..
            } => {
                let key_str = ctx.interner.resolve(*key);
                let accessor = vn_core::AccessorKind::Get.key(key_str);
                let sig = accessor_sig(
                    &EnumScope {
                        ctx,
                        bind,
                        name: &name,
                        enum_id,
                    },
                    key_str,
                    vn_core::AccessorKind::Get,
                    modifiers.is_static,
                    types,
                );
                let id = emit_member_fn(
                    Arc::from(format!("{name}.{accessor}")),
                    &[],
                    Some(*body),
                    ast_arena,
                    false,
                    false,
                    (!modifiers.is_static).then_some(()).and(this_cid),
                    (!modifiers.is_static).then_some(()).and(enum_id),
                    sig,
                    false,
                    ctx,
                    expr_table,
                    types,
                    out,
                );
                def.accessors.push(vn_tir::TirClassAccessor {
                    key: Arc::from(key_str),
                    func: id,
                    is_getter: true,
                    is_static: modifiers.is_static,
                    decorators: super::decorators::lower_decorator_exprs(
                        decorators,
                        ast_arena,
                        ctx,
                        expr_table,
                        types,
                        out,
                        &mut def.prelude,
                        None,
                    ),
                });
            }
            ClassMember::Setter {
                key,
                param,
                body: Some(body),
                modifiers,
                decorators,
                ..
            } => {
                let key_str = ctx.interner.resolve(*key);
                let accessor = vn_core::AccessorKind::Set.key(key_str);
                let sig = accessor_sig(
                    &EnumScope {
                        ctx,
                        bind,
                        name: &name,
                        enum_id,
                    },
                    key_str,
                    vn_core::AccessorKind::Set,
                    modifiers.is_static,
                    types,
                );
                let id = emit_member_fn(
                    Arc::from(format!("{name}.{accessor}")),
                    std::slice::from_ref(param),
                    Some(*body),
                    ast_arena,
                    false,
                    false,
                    (!modifiers.is_static).then_some(()).and(this_cid),
                    (!modifiers.is_static).then_some(()).and(enum_id),
                    sig,
                    false,
                    ctx,
                    expr_table,
                    types,
                    out,
                );
                def.accessors.push(vn_tir::TirClassAccessor {
                    key: Arc::from(key_str),
                    func: id,
                    is_getter: false,
                    is_static: modifiers.is_static,
                    decorators: super::decorators::lower_decorator_exprs(
                        decorators,
                        ast_arena,
                        ctx,
                        expr_table,
                        types,
                        out,
                        &mut def.prelude,
                        None,
                    ),
                });
            }
            ClassMember::Property {
                key,
                init,
                modifiers,
                decorators,
                ..
            } => {
                if !decorators.is_empty() {
                    let decos = super::decorators::lower_decorator_exprs(
                        decorators,
                        ast_arena,
                        ctx,
                        expr_table,
                        types,
                        out,
                        &mut def.prelude,
                        None,
                    );
                    if !decos.is_empty() {
                        def.property_decorators.push(vn_tir::TirPropertyDecorator {
                            key: Arc::from(ctx.interner.resolve(*key)),
                            is_static: modifiers.is_static,
                            decorators: decos,
                        });
                    }
                }
                if !modifiers.is_static
                    && let Some(e) = init
                    && let Some(slot) = shared_fields
                        .iter()
                        .position(|field| *field == ctx.interner.resolve(*key))
                {
                    let (pre, x) = lower_outer(
                        *e,
                        ast_arena,
                        ctx,
                        expr_table,
                        types,
                        out,
                        None,
                        name.rsplit_once("::").map(|(outer, _)| outer),
                    );
                    def.prelude.extend(pre);
                    def.field_defaults.push((slot as u16, x));
                }
                if modifiers.is_static {
                    let init_x = init.map(|e| {
                        let (pre, x) = lower_outer(
                            e,
                            ast_arena,
                            ctx,
                            expr_table,
                            types,
                            out,
                            None,
                            name.rsplit_once("::").map(|(outer, _)| outer),
                        );
                        def.prelude.extend(pre);
                        x
                    });
                    def.statics
                        .push((Arc::from(ctx.interner.resolve(*key)), init_x));
                }
            }
            ClassMember::Method { .. }
            | ClassMember::Getter { .. }
            | ClassMember::Setter { .. }
            | ClassMember::Field { .. } => {}
        }
    }
    def
}
