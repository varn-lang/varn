use super::context::FnEmitter;
use super::small_utils::assign_bin_op;
use std::sync::Arc;
use vn_core::ast::operators::AssignOp;
use vn_core::ast::operators::LogicalOp;
use vn_core::ast::ExprId;
use vn_tir::{BackendTy, Resolution, Span, TirArg, TirExpr, TirExprKind, TirStmt, TirUnOp};

#[derive(Clone)]
pub(super) enum AssignValue {
    Expr(ExprId),
    Lowered(TirExpr),
}

impl AssignValue {
    pub(super) fn source(&self) -> Option<ExprId> {
        match self {
            AssignValue::Expr(e) => Some(*e),
            AssignValue::Lowered(_) => None,
        }
    }
}

impl<'a> FnEmitter<'a> {
    pub(super) fn combine(
        &mut self,
        op: vn_core::BinOp,
        current: TirExpr,
        v: TirExpr,
        place: BackendTy,
        source: Option<ExprId>,
        span: Span,
    ) -> TirExpr {
        let extension = source
            .and_then(|e| self.m.desugar.compound_operator_calls.get(&e.index()))
            .cloned();
        if let Some(extension) = extension
            && let Some(method) = vn_core::capability::binary_operator_method(op)
        {
            let key = source.map(|e| e.index());
            return self.operator_call(method, extension, current, Some(v), place, span, key);
        }
        let (lhs, rhs, ty) = self.coerce_binary_operands(op, current, v, place);
        TirExpr {
            kind: TirExprKind::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn assign_value(&mut self, value: AssignValue) -> TirExpr {
        match value {
            AssignValue::Expr(e) => self.lower_expr(e),
            AssignValue::Lowered(t) => t,
        }
    }

    pub(crate) fn this_field_assign(&mut self, field: Arc<str>, value: TirExpr) -> TirStmt {
        let this = self.this_var(Span::EMPTY);
        let target = self.field_place(this, field, value.ty, Span::EMPTY);
        TirStmt::Expr(TirExpr {
            kind: TirExprKind::Assign {
                target: Box::new(target),
                value: Box::new(value),
            },
            ty: BackendTy::Void,
            res: Resolution::None,
            span: Span::EMPTY,
        })
    }

    pub(crate) fn this_param_field_assign(
        &mut self,
        field: Arc<str>,
        param: u32,
        ty: BackendTy,
    ) -> TirStmt {
        let value = TirExpr {
            kind: TirExprKind::Var,
            ty,
            res: Resolution::Param(param),
            span: Span::EMPTY,
        };
        self.this_field_assign(field, value)
    }

    pub(super) fn lower_extension_assign(
        &mut self,
        target: ExprId,
        value: AssignValue,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let at = self.ast_arena.expr(target).range.start.offset;
        let mangled = self.m.desugar.extension_set_members[&at].clone();
        let token = self
            .m
            .desugar
            .setter_type_args
            .get(&at)
            .cloned()
            .map(|received| TirArg::Expr(self.type_args_of_chosen(received)));
        let recv = self.lower_expr(match &self.ast_arena.expr(target).kind {
            vn_core::ast::ExprKind::Member { object, .. } => *object,
            vn_core::ast::ExprKind::IntLiteral { .. }
            | vn_core::ast::ExprKind::FloatLiteral { .. }
            | vn_core::ast::ExprKind::BigIntLiteral { .. }
            | vn_core::ast::ExprKind::DecimalLiteral { .. }
            | vn_core::ast::ExprKind::StrLiteral { .. }
            | vn_core::ast::ExprKind::CharLiteral { .. }
            | vn_core::ast::ExprKind::BoolLiteral { .. }
            | vn_core::ast::ExprKind::NullLiteral
            | vn_core::ast::ExprKind::Template { .. }
            | vn_core::ast::ExprKind::TaggedTemplate { .. }
            | vn_core::ast::ExprKind::Identifier { .. }
            | vn_core::ast::ExprKind::Missing
            | vn_core::ast::ExprKind::This
            | vn_core::ast::ExprKind::ImportMeta(_)
            | vn_core::ast::ExprKind::Super
            | vn_core::ast::ExprKind::Array { .. }
            | vn_core::ast::ExprKind::Object { .. }
            | vn_core::ast::ExprKind::Unary { .. }
            | vn_core::ast::ExprKind::Update { .. }
            | vn_core::ast::ExprKind::Binary { .. }
            | vn_core::ast::ExprKind::Logical { .. }
            | vn_core::ast::ExprKind::Assign { .. }
            | vn_core::ast::ExprKind::Conditional { .. }
            | vn_core::ast::ExprKind::Call { .. }
            | vn_core::ast::ExprKind::New { .. }
            | vn_core::ast::ExprKind::Function { .. }
            | vn_core::ast::ExprKind::Arrow { .. }
            | vn_core::ast::ExprKind::Sequence { .. }
            | vn_core::ast::ExprKind::Paren { .. }
            | vn_core::ast::ExprKind::Await { .. }
            | vn_core::ast::ExprKind::Yield { .. }
            | vn_core::ast::ExprKind::Spread { .. }
            | vn_core::ast::ExprKind::Pipeline { .. }
            | vn_core::ast::ExprKind::Range { .. }
            | vn_core::ast::ExprKind::NonNull { .. }
            | vn_core::ast::ExprKind::Try { .. }
            | vn_core::ast::ExprKind::As { .. }
            | vn_core::ast::ExprKind::Match { .. }
            | vn_core::ast::ExprKind::Is { .. }
            | vn_core::ast::ExprKind::With { .. }
            | vn_core::ast::ExprKind::MetaAccess { .. } => unreachable!(),
        });
        let v = self.assign_value(value);
        TirExpr {
            kind: TirExprKind::ExtensionCall {
                func: mangled,
                recv: Box::new(recv),
                args: std::iter::once(TirArg::Expr(v)).chain(token).collect(),
            },
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn lower_index_assign(
        &mut self,
        op: AssignOp,
        object: ExprId,
        property: ExprId,
        value: AssignValue,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let obj = self.lower_expr(object);
        let index = self.lower_expr(property);
        let source = value.source();
        let v = self.assign_value(value);
        let node_ty = obj
            .ty
            .non_nullable(self.tt)
            .indexed_element()
            .map_or(v.ty, |element| self.tt.get(element));
        let v = self.as_assigned(op, v, node_ty);
        let read_ty = self.keyed_read_ty(obj.ty, node_ty);
        let index_node = |object: TirExpr, index: TirExpr, ty: BackendTy| TirExpr {
            kind: TirExprKind::Index {
                object: Box::new(object),
                index: Box::new(index),
            },
            ty,
            res: Resolution::None,
            span,
        };
        let index_target = |object: TirExpr, index: TirExpr| index_node(object, index, node_ty);
        let plain = matches!(assign_bin_op(op), Ok(None));
        let (obj_w, index_w) = if plain {
            (obj, index)
        } else {
            (self.pin(obj), self.pin(index))
        };
        let rhs = match assign_bin_op(op) {
            Ok(None) => v,
            Ok(Some(bop)) => {
                let read = index_node(obj_w.clone(), index_w.clone(), read_ty);
                self.combine(bop, read, v, node_ty, source, span)
            }
            Err(()) => {
                let read = index_node(obj_w.clone(), index_w.clone(), read_ty);
                self.lower_logical_assign(op, read, v, span)
            }
        };
        TirExpr {
            kind: TirExprKind::Assign {
                target: Box::new(index_target(obj_w, index_w)),
                value: Box::new(rhs),
            },
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn lower_plain_assign(
        &mut self,
        op: AssignOp,
        target: ExprId,
        value: AssignValue,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        if self.is_value_field_place(target) {
            return self.lower_value_field_assign(op, target, value, span);
        }
        if let Some(assigned) = self.lower_accessor_assign(op, target, value.clone(), span) {
            return assigned;
        }
        self.place_target = true;
        let t = self.lower_expr(target);
        self.place_target = false;
        let t = match assign_bin_op(op) {
            Ok(None) => t,
            _ => self.pin_place(t),
        };
        let source = value.source();
        let v = self.assign_value(value);
        let declared = self.expr_ty(target);
        let v = self.as_assigned(op, v, declared);
        let rhs = self.assigned_rhs(op, t.clone(), v, source, span);
        let rhs = self.guard_dynamic(rhs, t.ty);
        let rhs = match self.declared_field(&t) {
            Some(declared) => self.held_as(rhs, declared),
            None => rhs,
        };
        TirExpr {
            kind: TirExprKind::Assign {
                target: Box::new(t),
                value: Box::new(rhs),
            },
            ty,
            res: Resolution::None,
            span,
        }
    }

    fn declared_field(&self, place: &TirExpr) -> Option<BackendTy> {
        let TirExprKind::Field { object, .. } = &place.kind else {
            return None;
        };
        if let Resolution::InterfaceMember(_) = place.res {
            return Some(BackendTy::Dynamic(vn_tir::DynReason::Boxed));
        }
        let Resolution::FieldSlot(slot) = place.res else {
            return None;
        };
        Some(self.class_of(object.ty)?.field_at(slot)?.ty)
    }

    pub(super) fn assigned_rhs(
        &mut self,
        op: AssignOp,
        current: TirExpr,
        v: TirExpr,
        source: Option<ExprId>,
        span: Span,
    ) -> TirExpr {
        match assign_bin_op(op) {
            Ok(None) => v,
            Ok(Some(bop)) => {
                let place = current.ty;
                self.combine(bop, current, v, place, source, span)
            }
            Err(()) => self.lower_logical_assign(op, current, v, span),
        }
    }

    pub(super) fn as_assigned(
        &mut self,
        op: AssignOp,
        value: TirExpr,
        place: BackendTy,
    ) -> TirExpr {
        match assign_bin_op(op) {
            Ok(Some(_)) => value,
            Ok(None) | Err(()) => self.widened(value, place),
        }
    }

    fn lower_logical_assign(
        &mut self,
        op: AssignOp,
        read: TirExpr,
        v: TirExpr,
        span: Span,
    ) -> TirExpr {
        let place_ty = read.ty;
        let applies = self.logical_assign_applies(op, read.clone(), span);
        let v = self.cast_to(v, place_ty);
        TirExpr {
            kind: TirExprKind::Select {
                cond: Box::new(applies),
                then_val: Box::new(v),
                else_val: Box::new(read),
            },
            ty: place_ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn logical_assign_applies(
        &mut self,
        op: AssignOp,
        read: TirExpr,
        span: Span,
    ) -> TirExpr {
        let (op, operand) = match op {
            AssignOp::Logical(LogicalOp::Nullish) => (TirUnOp::IsNull, read),
            AssignOp::Logical(LogicalOp::Or) => (
                TirUnOp::Scalar(vn_core::UnOp::Not),
                self.cast_to(read, BackendTy::Bool),
            ),
            AssignOp::Assign | AssignOp::Compound(_) | AssignOp::Logical(LogicalOp::And) => {
                return self.cast_to(read, BackendTy::Bool)
            }
        };
        TirExpr {
            kind: TirExprKind::Unary {
                op,
                operand: Box::new(operand),
            },
            ty: BackendTy::Bool,
            res: Resolution::None,
            span,
        }
    }
}
