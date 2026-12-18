use super::*;
use vn_core::ast::ClassMember;

pub(super) fn shared_fields_of<'a>(
    en: &vn_core::ast::EnumDecl,
    ctx: &ModuleCtx<'a>,
) -> Vec<&'a str> {
    en.body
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
        .collect()
}

pub(super) fn constructor_arity(en: &vn_core::ast::EnumDecl) -> Option<usize> {
    en.body.iter().find_map(|member| match member {
        ClassMember::Constructor { params, .. } => Some(params.len()),
        ClassMember::Method { .. }
        | ClassMember::Property { .. }
        | ClassMember::Field { .. }
        | ClassMember::Getter { .. }
        | ClassMember::Setter { .. } => None,
    })
}

pub(in super::super) fn emit_enum(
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
        super::super::functions::param_names_of(&en.type_params, ctx.interner),
    );
    super::super::functions::bound_params(types, &en.type_params, ctx);
    let def = emit_enum_in_scope(en, ast_arena, ctx, bind, expr_table, types, out);
    types.close_params();
    def
}
