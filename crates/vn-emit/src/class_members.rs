use super::body::ModuleCtx;
use super::decorators::lower_decorator_exprs;
use super::functions::{emit_member_fn, lower_outer};
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::ast::{AstArena, AstId};
use vn_sem::bind::BindResult;
use vn_sem::output::TypeEntry;
use vn_tir::{SigId, TirFunction, TyTable};

pub(super) fn class_info_sig(
    ctx: &ModuleCtx<'_>,
    class_id: Option<vn_tir::ClassId>,
    key: &str,
) -> SigId {
    class_id
        .and_then(|cid| {
            let info = &ctx.classes[cid.0 as usize];
            info.method_slot(key)
                .and_then(|s| info.method_at(s))
                .map(|e| e.sig)
        })
        .unwrap_or_else(|| unreachable!("every instance member of a class is in its vtable: {key}"))
}
fn emit_constructor(
    params: &[vn_core::ast::Param],
    body: Option<vn_core::ast::StmtId>,
    decorators: &[vn_core::ast::Decorator],
    class_name: &Arc<str>,
    class_id: Option<vn_tir::ClassId>,
    def: &mut vn_tir::TirClassDef,
    ast_arena: &AstArena,
    ctx: &ModuleCtx<'_>,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    out: &mut Vec<TirFunction>,
) {
    let sig = class_id
        .and_then(|cid| ctx.classes[cid.0 as usize].constructor)
        .unwrap_or_else(|| unreachable!("a written constructor has a signature: {class_name}"));
    let id = emit_member_fn(
        Arc::from(format!("{class_name}.constructor")),
        params,
        body,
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
    def.methods.push(vn_tir::TirClassMember {
        key: Arc::from(vn_core::TokenKind::Constructor.as_str()),
        func: id,
        is_static: false,
        is_private: false,
        decorators: lower_decorator_exprs(
            decorators,
            ast_arena,
            ctx,
            expr_table,
            types,
            out,
            &mut def.prelude,
            class_id,
        ),
    });
}

pub(super) fn emit_class_members(
    class: &vn_core::ast::ClassDecl,
    class_name: &Arc<str>,
    class_id: Option<vn_tir::ClassId>,
    def: &mut vn_tir::TirClassDef,
    ast_arena: &AstArena,
    bind: &BindResult,
    ctx: &ModuleCtx<'_>,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    types: &mut TyTable,
    out: &mut Vec<TirFunction>,
) {
    use vn_core::ast::ClassMember;
    if let Some(constructor) = class.positional_constructor() {
        emit_constructor(
            &constructor.params,
            None,
            &[],
            class_name,
            class_id,
            def,
            ast_arena,
            ctx,
            expr_table,
            types,
            out,
        );
    }
    for member in &class.body {
        match member {
            ClassMember::Constructor {
                params,
                body,
                decorators,
                ..
            } => emit_constructor(
                params,
                Some(*body),
                decorators,
                class_name,
                class_id,
                def,
                ast_arena,
                ctx,
                expr_table,
                types,
                out,
            ),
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
                        of: Arc::from(class_name.as_ref()),
                        name: Arc::from(key_str),
                    },
                    super::functions::param_names_of(type_params, ctx.interner),
                );
                super::functions::bound_params(types, type_params, ctx);
                let sig = if modifiers.is_static {
                    bind.type_members
                        .classes
                        .get(class_name)
                        .and_then(|info| {
                            super::functions::static_method_sig(&info.members, key_str, ctx, types)
                        })
                        .unwrap_or_else(|| class_info_sig(ctx, class_id, key_str))
                } else {
                    class_info_sig(ctx, class_id, key_str)
                };
                let takes_type_args =
                    bind.type_members
                        .classes
                        .get(class_name)
                        .is_some_and(|info| {
                            info.members.iter().any(|m| {
                                m.takes_type_args
                                    && m.is_static == modifiers.is_static
                                    && m.name.as_ref() == key_str
                            })
                        });
                let id = emit_member_fn(
                    Arc::from(format!("{class_name}.{key_str}")),
                    params,
                    Some(*body),
                    ast_arena,
                    modifiers.is_async,
                    modifiers.is_generator,
                    (!modifiers.is_static).then_some(()).and(class_id),
                    None,
                    sig,
                    takes_type_args,
                    ctx,
                    expr_table,
                    types,
                    out,
                );
                types.close_params();
                let decos = lower_decorator_exprs(
                    decorators,
                    ast_arena,
                    ctx,
                    expr_table,
                    types,
                    out,
                    &mut def.prelude,
                    class_id,
                );
                def.methods.push(vn_tir::TirClassMember {
                    key: Arc::from(key_str),
                    func: id,
                    is_static: modifiers.is_static,
                    is_private: matches!(
                        modifiers.visibility,
                        Some(vn_core::ast::operators::Visibility::Private)
                    ),
                    decorators: decos,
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
                let sig = if modifiers.is_static {
                    bind.type_members
                        .classes
                        .get(class_name)
                        .map(|info| info.members.as_slice())
                        .and_then(|members| {
                            super::functions::static_accessor_sig(
                                members,
                                key_str,
                                vn_core::AccessorKind::Get,
                                ctx,
                                types,
                            )
                        })
                        .unwrap_or_else(|| {
                            unreachable!("the binder records every static accessor: {key_str}")
                        })
                } else {
                    class_info_sig(ctx, class_id, &accessor)
                };
                let id = emit_member_fn(
                    Arc::from(format!("{class_name}.{accessor}")),
                    &[],
                    Some(*body),
                    ast_arena,
                    false,
                    false,
                    (!modifiers.is_static).then_some(()).and(class_id),
                    None,
                    sig,
                    false,
                    ctx,
                    expr_table,
                    types,
                    out,
                );
                let decos = lower_decorator_exprs(
                    decorators,
                    ast_arena,
                    ctx,
                    expr_table,
                    types,
                    out,
                    &mut def.prelude,
                    class_id,
                );
                def.accessors.push(vn_tir::TirClassAccessor {
                    key: Arc::from(key_str),
                    func: id,
                    is_getter: true,
                    is_static: modifiers.is_static,
                    decorators: decos,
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
                let sig = if modifiers.is_static {
                    bind.type_members
                        .classes
                        .get(class_name)
                        .map(|info| info.members.as_slice())
                        .and_then(|members| {
                            super::functions::static_accessor_sig(
                                members,
                                key_str,
                                vn_core::AccessorKind::Set,
                                ctx,
                                types,
                            )
                        })
                        .unwrap_or_else(|| {
                            unreachable!("the binder records every static accessor: {key_str}")
                        })
                } else {
                    class_info_sig(ctx, class_id, &accessor)
                };
                let ps = std::slice::from_ref(param);
                let id = emit_member_fn(
                    Arc::from(format!("{class_name}.{accessor}")),
                    ps,
                    Some(*body),
                    ast_arena,
                    false,
                    false,
                    (!modifiers.is_static).then_some(()).and(class_id),
                    None,
                    sig,
                    false,
                    ctx,
                    expr_table,
                    types,
                    out,
                );
                let decos = lower_decorator_exprs(
                    decorators,
                    ast_arena,
                    ctx,
                    expr_table,
                    types,
                    out,
                    &mut def.prelude,
                    class_id,
                );
                def.accessors.push(vn_tir::TirClassAccessor {
                    key: Arc::from(key_str),
                    func: id,
                    is_getter: false,
                    is_static: modifiers.is_static,
                    decorators: decos,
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
                    let decos = lower_decorator_exprs(
                        decorators,
                        ast_arena,
                        ctx,
                        expr_table,
                        types,
                        out,
                        &mut def.prelude,
                        class_id,
                    );
                    if !decos.is_empty() {
                        def.property_decorators.push(vn_tir::TirPropertyDecorator {
                            key: Arc::from(ctx.interner.resolve(*key)),
                            is_static: modifiers.is_static,
                            decorators: decos,
                        });
                    }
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
                            out.len() as u32,
                            class_id,
                            None,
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
}
