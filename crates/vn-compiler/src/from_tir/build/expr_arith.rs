use super::context::{Builder, Result};
use crate::ssa::ir::Value;
use vn_core::BinOp;
use vn_tir::{BackendTy, DynReason};
use vn_tir::{TirExpr, TirExprKind};
use vn_types::ssa::SsaOp;

impl<'m> Builder<'m> {
    pub(super) fn lower_binary(
        &mut self,
        op: BinOp,
        lhs: &TirExpr,
        rhs: &TirExpr,
        ty: BackendTy,
    ) -> Result<Value> {
        if op == BinOp::Add && ty == BackendTy::Str {
            return self.lower_str_chain(lhs, rhs);
        }
        let mut l = self.lower_expr(lhs)?;
        let mut r = self.lower_expr(rhs)?;
        let is_cmp = op.is_comparison();
        if !is_cmp && matches!(ty, BackendTy::Num(_) | BackendTy::Str) {
            l = self.coerce(l, ty);
            r = self.coerce(r, ty);
        }
        let (lt, rt) = (self.value_ty(l), self.value_ty(r));
        let unsigned_64 = BackendTy::Num(vn_core::NumKind::Int(vn_core::IntKind::U64));
        if lt == unsigned_64 || rt == unsigned_64 {
            return Ok(self.lower_u64_binary(op, l, r, unsigned_64));
        }
        let op_ty = if lt == rt
            && matches!(
                lt,
                BackendTy::Num(_) | BackendTy::Bool | BackendTy::Str | BackendTy::Char
            ) {
            lt
        } else {
            BackendTy::Dynamic(DynReason::Boxed)
        };
        if let BackendTy::Num(vn_core::NumKind::Int(kind)) = op_ty
            && kind.bits() < vn_core::IntKind::I64.bits()
        {
            if op == BinOp::Shl {
                return Ok(self.lower_narrow_shl(l, r, op_ty));
            }
            if op == BinOp::Ushr && kind.is_signed() {
                return Ok(self.lower_signed_narrow_ushr(l, r, kind));
            }
        }
        let result_ty = if is_cmp && op_ty != BackendTy::Dynamic(DynReason::Boxed) {
            BackendTy::Bool
        } else if op_ty != BackendTy::Dynamic(DynReason::Boxed) {
            op_ty
        } else {
            ty
        };
        let ty_slot = crate::ssa::emit::slot_kind_of(op_ty);
        let lhs_slot = crate::ssa::emit::slot_kind_of(self.value_ty(l));
        let rhs_slot = crate::ssa::emit::slot_kind_of(self.value_ty(r));
        let sel = vn_types::ssa::select_bin(op, ty_slot, lhs_slot, rhs_slot);
        let result = self.emit(
            SsaOp::Binary {
                op: sel,
                lhs: l,
                rhs: r,
            },
            result_ty,
        );
        Ok(if is_cmp {
            result
        } else {
            self.narrow_to(result, result_ty)
        })
    }

    fn int_const(&mut self, value: i64) -> Value {
        self.emit(SsaOp::ConstInt(value), BackendTy::INT)
    }

    fn lower_narrow_shl(&mut self, value: Value, amount: Value, ty: BackendTy) -> Value {
        let one = self.int_const(1);
        let scale = self.typed_binary(BinOp::Shl, one, amount, BackendTy::INT);
        let product = self.typed_binary(BinOp::Mul, value, scale, BackendTy::INT);
        self.narrow_to(product, ty)
    }

    fn lower_signed_narrow_ushr(
        &mut self,
        value: Value,
        amount: Value,
        kind: vn_core::IntKind,
    ) -> Value {
        let spare = i64::from(vn_core::IntKind::I64.bits() - kind.bits());
        let mask = self.int_const((1i64 << kind.bits()) - 1);
        let pattern = self.typed_binary(BinOp::BitAnd, value, mask, BackendTy::INT);
        let shifted = self.typed_binary(BinOp::Ushr, pattern, amount, BackendTy::INT);
        let spare = self.int_const(spare);
        let raised = self.typed_binary(BinOp::Shl, shifted, spare, BackendTy::INT);
        let extended = self.typed_binary(BinOp::Shr, raised, spare, BackendTy::INT);
        self.narrow_to(extended, BackendTy::Num(vn_core::NumKind::Int(kind)))
    }

    fn lower_str_chain(&mut self, lhs: &TirExpr, rhs: &TirExpr) -> Result<Value> {
        let mut parts = Vec::new();
        for operand in str_chain_operands(lhs, rhs) {
            let v = self.lower_expr(operand)?;
            parts.push(self.coerce(v, BackendTy::Str));
        }
        while parts.len() > MAX_BUILD_STR_PARTS {
            let rest = parts.split_off(MAX_BUILD_STR_PARTS);
            let head = self.emit(SsaOp::BuildStr { parts }, BackendTy::Str);
            parts = std::iter::once(head).chain(rest).collect();
        }
        Ok(match parts[..] {
            [] => self.emit(SsaOp::ConstStr("".into()), BackendTy::Str),
            [only] => only,
            [l, r] => self.emit(
                SsaOp::Binary {
                    op: vn_types::ssa::SsaBinOp::StrConcat,
                    lhs: l,
                    rhs: r,
                },
                BackendTy::Str,
            ),
            _ => self.emit(SsaOp::BuildStr { parts }, BackendTy::Str),
        })
    }

    pub(super) fn unwrap_proven(&mut self, v: Value, target: BackendTy) -> Value {
        let from = self.value_ty(v);
        if !matches!(from, BackendTy::Nullable(_)) || matches!(target, BackendTy::Nullable(_)) {
            return v;
        }
        let present = from.non_nullable(&self.tir.types);
        if super::ops::numeric_domain(present).is_none() {
            return v;
        }
        self.emit(SsaOp::Cast { operand: v }, present)
    }

    pub(super) fn u64_convert(&mut self, v: Value, conv: vn_core::ValueConv) -> Value {
        let ty = crate::ssa::verify::convert_result_ty(conv);
        self.emit(SsaOp::Convert { operand: v, conv }, ty)
    }

    fn typed_binary(&mut self, op: BinOp, l: Value, r: Value, ty: BackendTy) -> Value {
        let ty_slot = crate::ssa::emit::slot_kind_of(ty);
        let lhs_slot = crate::ssa::emit::slot_kind_of(self.value_ty(l));
        let rhs_slot = crate::ssa::emit::slot_kind_of(self.value_ty(r));
        let sel = vn_types::ssa::select_bin(op, ty_slot, lhs_slot, rhs_slot);
        self.emit(
            SsaOp::Binary {
                op: sel,
                lhs: l,
                rhs: r,
            },
            ty,
        )
    }

    fn lower_u64_binary(&mut self, op: BinOp, l: Value, r: Value, ty: BackendTy) -> Value {
        use vn_core::ValueConv as C;
        let boxed = BackendTy::Dynamic(DynReason::Boxed);
        match op {
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shr | BinOp::Ushr => {
                let (lb, rb) = (
                    self.u64_convert(l, C::U64ToBits),
                    self.u64_convert(r, C::U64ToBits),
                );
                let op = if op == BinOp::Shr { BinOp::Ushr } else { op };
                let bits = self.typed_binary(op, lb, rb, BackendTy::INT);
                self.u64_convert(bits, C::U64FromBits)
            }
            BinOp::Shl => {
                let amount = self.u64_convert(r, C::U64ToBits);
                let one = self.int_const(1);
                let bit = self.typed_binary(BinOp::Shl, one, amount, BackendTy::INT);
                let scale = self.u64_convert(bit, C::U64FromBits);
                let (lb, sb) = (
                    self.u64_convert(l, C::U64ToBigInt),
                    self.u64_convert(scale, C::U64ToBigInt),
                );
                let product = self.typed_binary(BinOp::Mul, lb, sb, boxed);
                self.narrow_to(product, ty)
            }
            BinOp::Pow => {
                let (base, exponent) = (
                    self.u64_convert(l, C::U64ToBits),
                    self.u64_convert(r, C::U64ToBits),
                );
                let bits = self.emit(
                    SsaOp::CallNativeOp {
                        object: base,
                        args: vec![exponent],
                        op_id: vn_core::runtime_ops::RuntimeOp::U64Pow.id(),
                    },
                    BackendTy::INT,
                );
                self.u64_convert(bits, C::U64FromBits)
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let (lb, rb) = (
                    self.u64_convert(l, C::U64ToBigInt),
                    self.u64_convert(r, C::U64ToBigInt),
                );
                let ty_slot = crate::ssa::emit::slot_kind_of(boxed);
                let lhs_slot = crate::ssa::emit::slot_kind_of(self.value_ty(lb));
                let rhs_slot = crate::ssa::emit::slot_kind_of(self.value_ty(rb));
                let sel = vn_types::ssa::select_bin(op, ty_slot, lhs_slot, rhs_slot);
                self.emit(
                    SsaOp::Binary {
                        op: sel,
                        lhs: lb,
                        rhs: rb,
                    },
                    BackendTy::Bool,
                )
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::In => {
                let (lb, rb) = (
                    self.u64_convert(l, C::U64ToBigInt),
                    self.u64_convert(r, C::U64ToBigInt),
                );
                let result = self.typed_binary(op, lb, rb, boxed);
                self.narrow_to(result, ty)
            }
        }
    }

    pub(super) fn narrow_to(&mut self, v: Value, ty: BackendTy) -> Value {
        let BackendTy::Num(kind) = ty else {
            return v;
        };
        match vn_core::ValueConv::narrow(kind) {
            Some(conv) => self.emit(SsaOp::Convert { operand: v, conv }, ty),
            None if self.value_ty(v) != ty => self.emit(SsaOp::Cast { operand: v }, ty),
            None => v,
        }
    }
}

const MAX_BUILD_STR_PARTS: usize = u8::MAX as usize;

fn str_chain_operands<'e>(lhs: &'e TirExpr, rhs: &'e TirExpr) -> Vec<&'e TirExpr> {
    let mut pending = vec![rhs, lhs];
    let mut operands = Vec::new();
    while let Some(e) = pending.pop() {
        if let TirExprKind::Binary {
            op: BinOp::Add,
            lhs,
            rhs,
        } = &e.kind
            && e.ty == BackendTy::Str
        {
            pending.push(rhs);
            pending.push(lhs);
        } else if !matches!(&e.kind, TirExprKind::StrLit(s) if s.is_empty()) {
            operands.push(e);
        }
    }
    operands
}
