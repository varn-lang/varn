use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::TypeKind;
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

pub(super) fn infer_member_type(
    checker: &mut Checker<'_>,
    rec: &mut Recorder,
    expr: ExprId,
    object: ExprId,
    property: ExprId,
    bind: &BindResult,
) -> Type {
    let arena = checker.ast_arena;
    let obj_ty_raw = checker.infer_type(rec, object, bind);
    let obj_ty = obj_ty_raw.non_nullified(&mut *std::sync::Arc::make_mut(&mut checker.ty_table));
    let obj_ty = if matches!(
        checker.ty_table.get(obj_ty.0),
        vn_core::TypeKind::Primitive(vn_core::LangPrimitive::Never)
    ) {
        obj_ty_raw
    } else {
        obj_ty
    };

    if obj_ty.is_error() {
        return obj_ty;
    }

    let Some(prop_name) = checker.property_name(property, bind) else {
        return vn_sem::infer::infer_expr_type(
            expr,
            arena,
            Some(&vn_sem::bind::BindView::new(bind, checker.resolver).settled(&rec.symbol_types)),
            &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
        );
    };

    let prop_name_str = prop_name.as_str();
    if let Some(ty) = checker.narrowed_member_read(rec, expr, bind) {
        return ty;
    }
    if let Some(class) = checker.namespaced_class(rec, object, &obj_ty, prop_name_str, bind) {
        return class;
    }
    let receiver = match &checker.cursor.current_class {
        Some(class) if matches!(arena.expr(object).kind, ExprKind::Super) => {
            Type::named_with_origin(
                class.to_string(),
                Some(bind.source_file.clone()),
                &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
            )
        }
        Some(_) | None => obj_ty,
    };
    let obj_kind = checker.ty_table.get(obj_ty.0);
    match obj_kind {
        TypeKind::Array(_elem) => {
            if prop_name_str == vn_core::MemberKey::Length.name() {
                return Type::primitive(
                    vn_core::LangPrimitive::INT,
                    &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
                );
            }
            if let Some(res) = checker.find_declared_member(&obj_ty, prop_name_str, bind) {
                let m_ty = checker.bound_to_receiver(res.0, receiver);
                if !m_ty.is_error() {
                    return m_ty;
                }
            }
        }
        TypeKind::Primitive(_)
        | TypeKind::Unique(..)
        | TypeKind::Literal(_)
        | TypeKind::This
        | TypeKind::Union(_)
        | TypeKind::Tuple(_)
        | TypeKind::Named(..)
        | TypeKind::Generic(..)
        | TypeKind::Fn(_)
        | TypeKind::Record(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => {
            if let Some(res) = checker.find_declared_member(&obj_ty, prop_name_str, bind) {
                let m_ty = checker.bound_to_receiver(res.0, receiver);
                if !m_ty.is_error() {
                    return m_ty;
                }
            }
        }
    }

    let inferred = vn_sem::infer::infer_expr_type(
        expr,
        arena,
        Some(&vn_sem::bind::BindView::new(bind, checker.resolver).settled(&rec.symbol_types)),
        &mut *std::sync::Arc::make_mut(&mut checker.ty_table),
    );
    if inferred == Type::Unknown {
        Type::Error
    } else {
        inferred
    }
}

pub(super) fn infer_binary_type(
    checker: &mut Checker<'_>,
    rec: &mut Recorder,
    op: vn_core::BinOp,
    left: ExprId,
    right: ExprId,
    bind: &BindResult,
) -> Type {
    use vn_core::BinOp;

    match op {
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge | BinOp::In => {
            Type::Bool
        }
        BinOp::Add
        | BinOp::Sub
        | BinOp::Mul
        | BinOp::Div
        | BinOp::Mod
        | BinOp::Pow
        | BinOp::BitAnd
        | BinOp::BitOr
        | BinOp::BitXor
        | BinOp::Shl
        | BinOp::Shr
        | BinOp::Ushr => {
            let l_raw = checker.infer_type(rec, left, bind);
            let r_raw = checker.infer_type(rec, right, bind);
            let l = l_raw.apparent(&checker.ty_table);
            let r = r_raw.apparent(&checker.ty_table);
            if l_raw.is_error() || r_raw.is_error() {
                return Type::Error;
            }
            if l.is_error() || r.is_error() {
                return Type::Error;
            }
            let unresolved = Type::Error;
            let (l, r) = vn_sem::types::numeric_ops::adopt_literal_operands(
                checker.ast_arena,
                left,
                right,
                l,
                r,
                &checker.ty_table,
            );
            match op {
                BinOp::Add => {
                    if matches!(
                        checker.ty_table.get(l.0),
                        TypeKind::Primitive(vn_core::LangPrimitive::Str)
                    ) || matches!(
                        checker.ty_table.get(r.0),
                        TypeKind::Primitive(vn_core::LangPrimitive::Str)
                    ) {
                        return Type::Str;
                    }
                    vn_sem::types::numeric_ops::numeric_binary_type(&l, &r, &checker.ty_table)
                        .unwrap_or(unresolved)
                }
                BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
                    vn_sem::types::numeric_ops::numeric_binary_type(&l, &r, &checker.ty_table)
                        .unwrap_or(unresolved)
                }
                BinOp::BitAnd
                | BinOp::BitOr
                | BinOp::BitXor
                | BinOp::Shl
                | BinOp::Shr
                | BinOp::Ushr => {
                    vn_sem::types::numeric_ops::integer_binary_type(&l, &r, &checker.ty_table)
                        .unwrap_or(unresolved)
                }
                BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Gt
                | BinOp::Le
                | BinOp::Ge
                | BinOp::In => unresolved,
            }
        }
    }
}
