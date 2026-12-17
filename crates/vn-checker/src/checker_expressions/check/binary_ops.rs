use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::ExprId;
use vn_core::source::SourceRange;
use vn_core::BinOp;
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    fn map_key_type(&self, ty: &Type) -> Option<Type> {
        ty.keyed_collection(&self.ty_table).map(|(key, _)| key)
    }

    pub(super) fn check_binary_operands(
        &mut self,
        rec: &mut Recorder,
        op: BinOp,
        left: ExprId,
        right: ExprId,
        range: SourceRange,
        bind: &BindResult,
    ) {
        let l_ty = self.infer_type(rec, left, bind);
        let r_ty = self.infer_type(rec, right, bind);
        if l_ty == Type::Void || r_ty == Type::Void {
            self.reject_void_value(&l_ty, self.ast_arena.expr(left).range);
            self.reject_void_value(&r_ty, self.ast_arena.expr(right).range);
            return;
        }
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            let left_rejected = self.reject_dynamic_operand(&l_ty, "operate on", range);
            let right_rejected = self.reject_dynamic_operand(&r_ty, "operate on", range);
            if left_rejected || right_rejected {
                return;
            }
        }
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            let is_null = |e: ExprId| {
                matches!(
                    self.ast_arena.expr(e).kind,
                    vn_core::ast::ExprKind::NullLiteral
                )
            };
            match (is_null(left), is_null(right)) {
                (false, true) => self.require_nullable(rec, left, "comparing it with null", bind),
                (true, false) => self.require_nullable(rec, right, "comparing it with null", bind),
                (true, true) | (false, false) => {}
            }
        }

        let l_base_raw = l_ty;
        let r_base_raw = r_ty;
        let l_base = l_base_raw.apparent(&self.ty_table);
        let r_base = r_base_raw.apparent(&self.ty_table);
        let is_type_param_b = |t: &Type, checker: &Checker| matches!(checker.ty_table.get(t.0), vn_core::TypeKind::Named(n, _) if checker.generics.active_type_params.contains(bind.interner.resolve(n)));
        if !l_base.is_error()
            && !r_base.is_error()
            && !is_type_param_b(&l_base, self)
            && !is_type_param_b(&r_base, self)
        {
            let both_numeric = l_base.is_numeric() && r_base.is_numeric();
            let (l_eff, r_eff) = vn_sem::types::numeric_ops::adopt_literal_operands(
                self.ast_arena,
                left,
                right,
                l_base,
                r_base,
                &self.ty_table,
            );
            if both_numeric {
                self.record_literal_adoption(rec, &r_base, left);
                self.record_literal_adoption(rec, &l_base, right);
            }
            if matches!(op, BinOp::Eq | BinOp::Ne) {
                self.literal_fits(rec, &r_base, left, bind, 0);
                self.literal_fits(rec, &l_base, right, bind, 0);
            }
            let same_numeric = both_numeric
                && vn_sem::types::numeric_ops::numeric_operands_compatible(
                    &l_eff,
                    &r_eff,
                    &self.ty_table,
                );
            let valid = match op {
                BinOp::Add => same_numeric || (l_base == Type::Str && r_base == Type::Str),
                BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => same_numeric,
                BinOp::BitAnd
                | BinOp::BitOr
                | BinOp::BitXor
                | BinOp::Shl
                | BinOp::Shr
                | BinOp::Ushr => {
                    vn_sem::types::numeric_ops::integer_binary_type(&l_eff, &r_eff, &self.ty_table)
                        .is_some()
                }
                BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                    same_numeric
                        || (l_base == Type::Str && r_base == Type::Str)
                        || (l_base == Type::Char && r_base == Type::Char)
                        || (l_base == r_base
                            && matches!(
                                self.ty_table.get(l_base.0),
                                vn_core::TypeKind::Unique(_, _, base) if base.is_ordered()
                            ))
                }
                BinOp::Eq | BinOp::Ne => {
                    if both_numeric {
                        same_numeric
                    } else {
                        l_ty == Type::Null
                            || r_ty == Type::Null
                            || self.value_fits(rec, &l_ty, &r_ty, Some(right), Some(bind))
                            || self.value_fits(rec, &r_ty, &l_ty, Some(left), Some(bind))
                    }
                }
                BinOp::In => self
                    .map_key_type(&r_base)
                    .is_some_and(|key| self.types_compatible_cached(&key, &l_base, Some(bind))),
            };
            if !valid && op == BinOp::In {
                let r_ty_s = r_ty.display(&self.ty_table, &bind.interner);
                self.emit(
                    Diagnostic::error(
                        ErrorCode::InvalidTypeOperator,
                        format!(
                            "'in' tests whether a Map holds a key, and '{r_ty_s}' is not a Map with a key of the left type: use .has(..) or .includes(..) for anything else"
                        ),
                    )
                    .with_range(range),
                );
            } else if !valid {
                let l_ty_s = l_ty.display(&self.ty_table, &bind.interner);
                let r_ty_s = r_ty.display(&self.ty_table, &bind.interner);
                self.emit(
                    Diagnostic::error(
                        ErrorCode::InvalidTypeOperator,
                        format!(
                            "invalid binary operation '{}' between '{}' and '{}'",
                            op.symbol(),
                            l_ty_s,
                            r_ty_s
                        ),
                    )
                    .with_range(range),
                );
            }
        }
    }
}
