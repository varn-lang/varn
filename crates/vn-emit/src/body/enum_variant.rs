use super::context::FnEmitter;
use vn_core::ast::{Arg, AstId, ExprId, ExprKind};
use vn_tir::{BackendTy, EnumId, Resolution, Span, TirExpr, TirExprKind};

impl<'a> FnEmitter<'a> {
    pub(super) fn enum_variant_of(&self, object: &TirExpr, variant: &str) -> Option<(EnumId, i64)> {
        let (enum_id, _) = self.enum_object_of(object)?;
        self.variant_of(enum_id, variant)
    }

    pub(super) fn bare_variant(&mut self, e: ExprId, variant: &str) -> Option<(EnumId, i64)> {
        let table = self.m.checker_table;
        let checked = self.expr_table.get(&e.index())?.ty;
        let value = if let vn_core::TypeKind::Fn(fid) = table.get(checked.0) {
            vn_sem::types::Type::resolved(table.get_function(fid).return_type)
        } else {
            checked
        };
        let lowered = crate::ty::lower_type(&value, table, self.m.interner, self.tt, self.m.names);
        let BackendTy::Enum(enum_id, _) = lowered else {
            return None;
        };
        self.variant_of(enum_id, variant)
    }

    pub(super) fn bare_variant_call(
        &mut self,
        call_id: AstId,
        callee: ExprId,
        args: &[Arg],
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        let ExprKind::Identifier { name } = &self.ast_arena.expr(callee).kind else {
            return None;
        };
        let variant = self.m.interner.resolve(*name);
        if !matches!(self.resolve_name(variant), Resolution::ByName { .. }) {
            return None;
        }
        let (enum_id, tag) = self.bare_variant(callee, variant)?;
        let args = self.lower_call_args(call_id, args);
        Some(make_variant(enum_id, tag, args, ty, span))
    }

    fn variant_of(&self, enum_id: EnumId, variant: &str) -> Option<(EnumId, i64)> {
        let info = self.m.enums.get(enum_id.0 as usize)?;
        let v = info.variants.iter().find(|v| v.name.as_ref() == variant)?;
        Some((enum_id, v.tag))
    }
}

pub(super) fn make_variant(
    enum_id: EnumId,
    tag: i64,
    args: Vec<vn_tir::TirArg>,
    ty: BackendTy,
    span: Span,
) -> TirExpr {
    let ty = match ty.representation() {
        BackendTy::Enum(id, _) if id == enum_id => ty.representation(),
        BackendTy::Literal(_)
        | BackendTy::Unique(..)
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
        | BackendTy::ClassObject(_)
        | BackendTy::Generator(_)
        | BackendTy::AsyncGenerator(_)
        | BackendTy::Task(_)
        | BackendTy::TaskHandle(_)
        | BackendTy::Tuple(_)
        | BackendTy::Class(..)
        | BackendTy::Record(_)
        | BackendTy::Enum(..)
        | BackendTy::Fn(_)
        | BackendTy::Nullable(_)
        | BackendTy::Void
        | BackendTy::Never
        | BackendTy::Dynamic(_) => BackendTy::enumeration(enum_id),
    };
    TirExpr {
        kind: TirExprKind::MakeVariant { args },
        ty,
        res: Resolution::EnumVariant { enum_id, tag },
        span,
    }
}
