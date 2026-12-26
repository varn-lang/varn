use super::context::FnEmitter;
use super::expr_assign::AssignValue;
use super::small_utils::int_lit;
use vn_core::ast::operators::{AssignOp, UpdateOp};
use vn_core::ast::ExprId;
use vn_core::BinOp;
use vn_tir::{BackendTy, Resolution, Span, TirExpr, TirExprKind, TirStmt};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_index_update(
        &mut self,
        op: UpdateOp,
        object: ExprId,
        property: ExprId,
        prefix: bool,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let obj = self.lower_expr(object);
        let index = self.lower_expr(property);
        let node_ty = obj
            .ty
            .non_nullable(self.tt)
            .indexed_element()
            .map_or(ty, |element| self.tt.get(element));
        let read_ty = self.keyed_read_ty(obj.ty, node_ty);
        let obj_h = self.pin(obj);
        let index_h = self.pin(index);
        let read = TirExpr {
            kind: TirExprKind::Index {
                object: Box::new(obj_h.clone()),
                index: Box::new(index_h.clone()),
            },
            ty: read_ty,
            res: Resolution::None,
            span,
        };
        let bop = match op {
            UpdateOp::Increment => BinOp::Add,
            UpdateOp::Decrement => BinOp::Sub,
        };
        let step = self.update_step(node_ty);
        let old = if prefix {
            read.clone()
        } else {
            self.hoist(read.clone())
        };
        let (lhs, rhs, nty) = self.coerce_binary_operands(bop, old.clone(), step, node_ty);
        let stepped = TirExpr {
            kind: TirExprKind::Binary {
                op: bop,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
            ty: nty,
            res: Resolution::None,
            span,
        };
        let assign = TirExpr {
            kind: TirExprKind::Assign {
                target: Box::new(TirExpr {
                    kind: TirExprKind::Index {
                        object: Box::new(obj_h),
                        index: Box::new(index_h),
                    },
                    ty: node_ty,
                    res: Resolution::None,
                    span,
                }),
                value: Box::new(stepped),
            },
            ty: nty,
            res: Resolution::None,
            span,
        };
        if prefix {
            return assign;
        }
        self.pending.push(TirStmt::Expr(assign));
        old
    }

    fn update_step(&mut self, place: BackendTy) -> TirExpr {
        if place == BackendTy::FLOAT {
            self.cast_to(int_lit(1), BackendTy::FLOAT)
        } else {
            int_lit(1)
        }
    }

    pub(super) fn lower_plain_update(
        &mut self,
        op: UpdateOp,
        operand: ExprId,
        prefix: bool,
        span: Span,
    ) -> TirExpr {
        let bop = match op {
            UpdateOp::Increment => BinOp::Add,
            UpdateOp::Decrement => BinOp::Sub,
        };
        let value_field = self.is_value_field_place(operand);
        if !value_field {
            let place = self.expr_ty(operand);
            let step = self.update_step(place);
            let stepped = self.lower_accessor_assign(
                AssignOp::Compound(bop),
                operand,
                AssignValue::Lowered(step),
                span,
            );
            if let Some(stepped) = stepped {
                return stepped;
            }
        }
        self.place_target = !value_field;
        let t = self.lower_expr(operand);
        self.place_target = false;
        let t = if value_field { t } else { self.pin_place(t) };
        let step = self.update_step(t.ty);

        let old = if prefix {
            t.clone()
        } else {
            self.hoist(t.clone())
        };
        let (lhs, rhs, nty) = self.coerce_binary_operands(bop, old.clone(), step, t.ty);
        let stepped = TirExpr {
            kind: TirExprKind::Binary {
                op: bop,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
            ty: nty,
            res: Resolution::None,
            span,
        };
        if value_field {
            let stepped = self.pin(stepped);
            self.store_value_field(operand, stepped.clone(), span);
            return if prefix { stepped } else { old };
        }
        let assign = TirExpr {
            kind: TirExprKind::Assign {
                target: Box::new(t),
                value: Box::new(stepped),
            },
            ty: nty,
            res: Resolution::None,
            span,
        };
        if prefix {
            return assign;
        }

        self.pending.push(TirStmt::Expr(assign));
        old
    }
}
