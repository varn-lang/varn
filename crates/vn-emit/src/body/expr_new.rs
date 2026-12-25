use super::call_contract::Callee;
use super::context::FnEmitter;
use crate::ty::NameResolver;
use vn_core::ast::{Arg, AstId, ExprId, ExprKind};
use vn_tir::{BackendTy, Resolution, Span, TirExpr, TirExprKind};

impl<'a> FnEmitter<'a> {
    fn instance_args(&mut self, at: AstId) -> Vec<BackendTy> {
        let Some(entry) = self.expr_table.get(&at) else {
            return Vec::new();
        };
        let table = self.m.checker_table;
        let vn_core::TypeKind::Generic(_, args, _) = table.get(entry.ty.0) else {
            return Vec::new();
        };
        table
            .get_list(args)
            .to_vec()
            .into_iter()
            .map(|arg| {
                crate::ty::lower_type(
                    &vn_sem::types::Type::resolved(arg),
                    table,
                    self.m.interner,
                    self.tt,
                    self.m.names,
                )
            })
            .collect()
    }

    pub(super) fn lower_new(
        &mut self,
        call_id: AstId,
        callee: ExprId,
        args: &[Arg],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let class = match &self.ast_arena.expr(callee).kind {
            ExprKind::Identifier { name } => self.class_named(self.m.interner.resolve(*name)),

            ExprKind::Member {
                object,
                property,
                computed: false,
                ..
            } => self
                .namespace_member(*object, *property)
                .and_then(|path| self.m.names.class_id(&path)),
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
        let targs = self.lower_call_args(call_id, args);
        let built = class.or(ty.non_nullable(self.tt).class_id());
        let ctor_sig = built.and_then(|c| crate::tables::inherited_constructor(self.m.classes, c));
        let targs = self.fill_omitted(targs, Some(call_id), ctor_sig);
        let reached_by = if let ExprKind::Identifier { name } = &self.ast_arena.expr(callee).kind {
            let name = self.m.interner.resolve(*name);
            matches!(self.resolve_name(name), Resolution::GlobalSlot(_)).then_some(name)
        } else {
            None
        };
        let imported = built.filter(|c| {
            let binding = self
                .m
                .classes
                .get(c.0 as usize)
                .and_then(|info| info.import_binding.as_deref());
            class.is_none() && ctor_sig.is_some() && binding.is_some() && binding == reached_by
        });
        let class = class.or(imported);
        let c = self.lower_callee(callee);
        let (target, targs) =
            self.settle_args(Some(call_id), Callee::Value(c), targs, ctor_sig, span);
        match class {
            Some(class) => TirExpr {
                kind: TirExprKind::New {
                    class,
                    type_args: self.instance_args(call_id),
                    args: targs,
                },
                ty,
                res: Resolution::None,
                span,
            },
            None => TirExpr {
                kind: TirExprKind::Call {
                    callee: Box::new(target.into_expr()),
                    args: targs,
                },
                ty,
                res: Resolution::None,
                span,
            },
        }
    }
}
