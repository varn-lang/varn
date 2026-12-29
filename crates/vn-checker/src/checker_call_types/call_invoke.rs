use super::CallTypeCtx;
use crate::checker_type_inferences::collect_type_inferences;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::ast::{Arg, ExprId, ExprKind, TypeNode};
use vn_core::{Atom, TypeKind};
use vn_sem::resolve::resolve_type_node;
use vn_sem::types::Type;

pub(super) fn infer_invoke(
    c: &mut CallTypeCtx,
    callee: ExprId,
    type_args: &[TypeNode],
    args: &[Arg],
) -> Option<Type> {
    let arena = c.ast_arena;
    let interner = c.interner;
    let callee_name = match &arena.expr(callee).kind {
        ExprKind::Identifier { name } => Some(*name),
        ExprKind::IntLiteral { .. }
        | ExprKind::FloatLiteral { .. }
        | ExprKind::BigIntLiteral { .. }
        | ExprKind::DecimalLiteral { .. }
        | ExprKind::StrLiteral { .. }
        | ExprKind::CharLiteral { .. }
        | ExprKind::BoolLiteral { .. }
        | ExprKind::NullLiteral
        | ExprKind::Template { .. }
        | ExprKind::TaggedTemplate { .. }
        | ExprKind::Missing
        | ExprKind::This
        | ExprKind::ImportMeta(_)
        | ExprKind::Super
        | ExprKind::Array { .. }
        | ExprKind::Object { .. }
        | ExprKind::Unary { .. }
        | ExprKind::Update { .. }
        | ExprKind::Binary { .. }
        | ExprKind::Logical { .. }
        | ExprKind::Assign { .. }
        | ExprKind::Conditional { .. }
        | ExprKind::Member { .. }
        | ExprKind::Call { .. }
        | ExprKind::New { .. }
        | ExprKind::Function { .. }
        | ExprKind::Arrow { .. }
        | ExprKind::Sequence { .. }
        | ExprKind::Paren { .. }
        | ExprKind::Await { .. }
        | ExprKind::Yield { .. }
        | ExprKind::Spread { .. }
        | ExprKind::Pipeline { .. }
        | ExprKind::Range { .. }
        | ExprKind::NonNull { .. }
        | ExprKind::Try { .. }
        | ExprKind::As { .. }
        | ExprKind::Match { .. }
        | ExprKind::Is { .. }
        | ExprKind::With { .. }
        | ExprKind::MetaAccess { .. } => None,
    };

    if let Some(callee_name) = callee_name {
        let callee_name_str = interner.resolve(callee_name);
        if let Some(ty) = c.fn_map.get(callee_name_str) {
            let ty = *ty;
            if let Some(tps) = c.fn_type_params.get(callee_name_str) {
                let tps = tps.clone();
                let ctx = c.ctx;
                let mut mapping: FxHashMap<Atom, Type> = FxHashMap::default();
                for (i, tp) in tps.iter().enumerate() {
                    if let Some(node) = type_args.get(i) {
                        let resolved = resolve_type_node(node, ctx, c.table);
                        mapping.insert(Atom::of(tp), resolved);
                    }
                }
                if mapping.len() < tps.len() {
                    infer_from_arguments(c, callee_name_str, &tps, args, &mut mapping);
                }
                let known = ty.instantiate_signature(&mapping, c.table);
                let unknown = tps
                    .iter()
                    .map(|tp| Atom::of(tp))
                    .filter(|tp| !mapping.contains_key(tp))
                    .map(|tp| (tp, Type::Unknown))
                    .collect();
                if known.instantiate_signature(&unknown, c.table) != known {
                    return Some(Type::Unknown);
                }
                return Some(known);
            }
            return Some(ty);
        }
    }

    let callee_ty = c.infer(callee)?;
    match c.table.get(callee_ty.0) {
        TypeKind::Fn(fid) => Some(Type::resolved(c.table.get_function(fid).return_type)),
        TypeKind::Primitive(_)
        | TypeKind::Unique(..)
        | TypeKind::Literal(_)
        | TypeKind::This
        | TypeKind::Array(_)
        | TypeKind::Union(_)
        | TypeKind::Tuple(_)
        | TypeKind::Named(..)
        | TypeKind::Generic(..)
        | TypeKind::Record(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => None,
    }
}

fn infer_from_arguments(
    c: &mut CallTypeCtx,
    callee: &str,
    type_params: &[Arc<str>],
    args: &[Arg],
    mapping: &mut FxHashMap<Atom, Type>,
) {
    let Some(signature) = c.sym_map.get(callee) else {
        return;
    };
    let TypeKind::Fn(signature) = c.table.get(signature.0) else {
        return;
    };
    let params = c.table.get_function(signature).params.clone();
    let mut found = FxHashMap::default();
    for (param, arg) in params.iter().take_while(|param| !param.is_rest).zip(args) {
        let Arg::Positional(value) = arg else {
            break;
        };
        let Some(given) = c.infer(*value).filter(|ty| !ty.awaits_inference()) else {
            continue;
        };
        collect_type_inferences(
            &Type::resolved(param.ty),
            &given,
            type_params,
            &mut found,
            c.table,
        );
    }
    for (name, ty) in found {
        mapping.entry(Atom::of(&name)).or_insert(ty);
    }
}
