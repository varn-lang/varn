use super::context::{Builder, Result};
use crate::ssa::ir::Value;
use vn_core::BinOp;
use vn_tir::{BackendTy, DynReason};
use vn_tir::{TirExpr, TirExprKind, TirUnOp};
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

    fn unwrap_proven(&mut self, v: Value, target: BackendTy) -> Value {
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

    fn u64_convert(&mut self, v: Value, conv: vn_core::ValueConv) -> Value {
        let ty = crate::ssa::verify::convert_result_ty(conv);
        self.emit(SsaOp::Convert { operand: v, conv }, ty)
    }

    fn u64_binary(&mut self, op: BinOp, l: Value, r: Value, ty: BackendTy) -> Value {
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
                let bits = self.u64_binary(op, lb, rb, BackendTy::INT);
                self.u64_convert(bits, C::U64FromBits)
            }
            BinOp::Shl => {
                let (lb, rb) = (
                    self.u64_convert(l, C::U64ToBigInt),
                    self.u64_convert(r, C::U64ToBigInt),
                );
                let two = self.emit(SsaOp::ConstBigInt(std::sync::Arc::from("2")), boxed);
                let scale = self.u64_binary(BinOp::Pow, two, rb, boxed);
                let product = self.u64_binary(BinOp::Mul, lb, scale, boxed);
                self.narrow_to(product, ty)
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
            BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Div
            | BinOp::Mod
            | BinOp::Pow
            | BinOp::In => {
                let (lb, rb) = (
                    self.u64_convert(l, C::U64ToBigInt),
                    self.u64_convert(r, C::U64ToBigInt),
                );
                let result = self.u64_binary(op, lb, rb, boxed);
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

    pub(super) fn lower_unary(
        &mut self,
        op: TirUnOp,
        operand: &TirExpr,
        ty: BackendTy,
    ) -> Result<Value> {
        let v = self.lower_expr(operand)?;
        match op {
            TirUnOp::IsNull => match self.value_ty(v) {
                BackendTy::Literal(_) | BackendTy::Num(_) | BackendTy::Bool => {
                    Ok(self.emit(SsaOp::ConstBool(false), BackendTy::Bool))
                }
                BackendTy::Str
                | BackendTy::Char
                | BackendTy::Bytes
                | BackendTy::Enum(_)
                | BackendTy::Fn(_)
                | BackendTy::Dynamic(_)
                | BackendTy::Decimal
                | BackendTy::BigInt
                | BackendTy::Void
                | BackendTy::Never
                | BackendTy::Array(_)
                | BackendTy::Map(..)
                | BackendTy::Set(_)
                | BackendTy::Range(_)
                | BackendTy::Tuple(_)
                | BackendTy::Class(_)
                | BackendTy::Nullable(_) => {
                    Ok(self.emit(SsaOp::IsNull { operand: v }, BackendTy::Bool))
                }
            },
            TirUnOp::Present => {
                self.emit_effect(SsaOp::AssertNotNull { operand: v });
                Ok(v)
            }
            TirUnOp::ToStr => Ok(self.emit(SsaOp::ToString { operand: v }, BackendTy::Str)),
            TirUnOp::Scalar(vn_core::UnOp::BitNot)
                if ty == BackendTy::Num(vn_core::NumKind::Int(vn_core::IntKind::U64)) =>
            {
                let bits = self.u64_convert(v, vn_core::ValueConv::U64ToBits);
                let slot = crate::ssa::emit::slot_kind_of(self.value_ty(bits));
                let sel =
                    vn_types::ssa::select_un(vn_core::UnOp::BitNot, slot).ok_or_else(|| {
                        crate::OptError::Internal("from_tir: unsupported unary op".to_owned())
                    })?;
                let inverted = self.emit(
                    SsaOp::Unary {
                        op: sel,
                        operand: bits,
                    },
                    BackendTy::INT,
                );
                Ok(self.u64_convert(inverted, vn_core::ValueConv::U64FromBits))
            }
            TirUnOp::Scalar(vn_core::UnOp::BitNot) if matches!(ty, BackendTy::Num(vn_core::NumKind::Int(k)) if !k.is_signed() && k != vn_core::IntKind::I64) =>
            {
                let BackendTy::Num(vn_core::NumKind::Int(kind)) = ty else {
                    return Ok(v);
                };
                let mask = self.emit(SsaOp::ConstInt(kind.max() as i64), ty);
                let ty_slot = crate::ssa::emit::slot_kind_of(ty);
                let lhs_slot = crate::ssa::emit::slot_kind_of(self.value_ty(v));
                let rhs_slot = crate::ssa::emit::slot_kind_of(self.value_ty(mask));
                let sel = vn_types::ssa::select_bin(BinOp::BitXor, ty_slot, lhs_slot, rhs_slot);
                Ok(self.emit(
                    SsaOp::Binary {
                        op: sel,
                        lhs: v,
                        rhs: mask,
                    },
                    ty,
                ))
            }
            TirUnOp::Scalar(op) => {
                if op == vn_core::UnOp::KindOf {
                    return Ok(self.emit(SsaOp::KindOf { operand: v }, BackendTy::Str));
                }
                let slot = crate::ssa::emit::slot_kind_of(self.value_ty(v));
                let sel = vn_types::ssa::select_un(op, slot).ok_or_else(|| {
                    crate::OptError::Internal("from_tir: unsupported unary op".to_owned())
                })?;
                let result = self.emit(
                    SsaOp::Unary {
                        op: sel,
                        operand: v,
                    },
                    ty,
                );
                Ok(
                    if matches!(op, vn_core::UnOp::Neg | vn_core::UnOp::BitNot) {
                        self.narrow_to(result, ty)
                    } else {
                        result
                    },
                )
            }
        }
    }

    fn static_truthiness(&mut self, v: Value) -> Option<Value> {
        match self.value_ty(v) {
            BackendTy::Bool => Some(v),
            BackendTy::Literal(_) => None,
            BackendTy::Num(_)
            | BackendTy::Str
            | BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(_) => Some(self.emit(SsaOp::ConstBool(true), BackendTy::Bool)),
            BackendTy::Nullable(inner) => match self.tir.types.get(inner) {
                BackendTy::Literal(_) => None,
                BackendTy::Num(_)
                | BackendTy::Str
                | BackendTy::Array(_)
                | BackendTy::Map(..)
                | BackendTy::Set(_)
                | BackendTy::Range(_)
                | BackendTy::Tuple(_)
                | BackendTy::Class(_) => {
                    let absent = self.emit(SsaOp::IsNull { operand: v }, BackendTy::Bool);
                    let slot = crate::ssa::emit::slot_kind_of(self.value_ty(absent));
                    let sel = vn_types::ssa::select_un(vn_core::UnOp::Not, slot)?;
                    Some(self.emit(
                        SsaOp::Unary {
                            op: sel,
                            operand: absent,
                        },
                        BackendTy::Bool,
                    ))
                }
                BackendTy::Bool
                | BackendTy::Dynamic(_)
                | BackendTy::Char
                | BackendTy::Bytes
                | BackendTy::Enum(_)
                | BackendTy::Fn(_)
                | BackendTy::Decimal
                | BackendTy::BigInt
                | BackendTy::Void
                | BackendTy::Never
                | BackendTy::Nullable(_) => None,
            },
            BackendTy::Dynamic(_)
            | BackendTy::Char
            | BackendTy::Bytes
            | BackendTy::Enum(_)
            | BackendTy::Fn(_)
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Void
            | BackendTy::Never => None,
        }
    }

    pub(super) fn lower_cast(
        &mut self,
        operand: &TirExpr,
        node_ty: vn_tir::BackendTy,
        ty: BackendTy,
    ) -> Result<Value> {
        use vn_core::NumericDomain as D;
        let v = self.lower_expr(operand)?;
        if ty == BackendTy::Bool {
            if let Some(holds) = self.static_truthiness(v) {
                return Ok(holds);
            }
            let absent_slot = crate::ssa::emit::slot_kind_of(self.value_ty(v));
            let absent_sel =
                vn_types::ssa::select_un(vn_core::UnOp::Not, absent_slot).ok_or_else(|| {
                    crate::OptError::Internal("from_tir: unsupported unary op".to_owned())
                })?;
            let absent = self.emit(
                SsaOp::Unary {
                    op: absent_sel,
                    operand: v,
                },
                BackendTy::Bool,
            );
            let double_slot = crate::ssa::emit::slot_kind_of(self.value_ty(absent));
            let double_sel =
                vn_types::ssa::select_un(vn_core::UnOp::Not, double_slot).ok_or_else(|| {
                    crate::OptError::Internal("from_tir: unsupported unary op".to_owned())
                })?;
            return Ok(self.emit(
                SsaOp::Unary {
                    op: double_sel,
                    operand: absent,
                },
                BackendTy::Bool,
            ));
        }
        let v = self.unwrap_proven(v, node_ty);
        let unsigned_64 = BackendTy::Num(vn_core::NumKind::Int(vn_core::IntKind::U64));
        if node_ty == unsigned_64 {
            let whole = match super::ops::numeric_domain(self.value_ty(v).representation()) {
                Some(D::Float) => self.u64_convert(v, vn_core::ValueConv::FloatToBigInt),
                Some(D::Decimal) => self.u64_convert(v, vn_core::ValueConv::DecimalToBigInt),
                Some(D::Int | D::BigInt) | None => v,
            };
            return Ok(self.narrow_to(whole, node_ty));
        }
        let v = if self.value_ty(v) == BackendTy::Num(vn_core::NumKind::Int(vn_core::IntKind::U64))
            && matches!(node_ty, BackendTy::Num(vn_core::NumKind::Int(k)) if k != vn_core::IntKind::U64)
        {
            self.u64_convert(v, vn_core::ValueConv::DynToInt)
        } else {
            v
        };
        let from = match self.value_ty(v) {
            literal @ BackendTy::Literal(_) => super::ops::numeric_domain(literal.representation()),
            BackendTy::Num(vn_core::NumKind::Int(_)) => Some(D::Int),
            BackendTy::Num(vn_core::NumKind::Float(_)) => Some(D::Float),
            BackendTy::Bool
            | BackendTy::Str
            | BackendTy::Char
            | BackendTy::Bytes
            | BackendTy::Enum(_)
            | BackendTy::Fn(_)
            | BackendTy::Dynamic(_)
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(_)
            | BackendTy::Nullable(_) => super::ops::numeric_domain(operand.ty)
                .filter(|d| matches!(d, D::BigInt | D::Decimal)),
        };
        let to = super::ops::numeric_domain(node_ty);
        let conv = match (from, to) {
            (Some(f), Some(t)) if f == t => return Ok(self.narrow_to(v, node_ty)),
            (Some(f), Some(t)) => vn_core::ValueConv::between(f, t),
            (None, Some(D::Int)) => Some(vn_core::ValueConv::DynToInt),
            (None, Some(D::Float)) => Some(vn_core::ValueConv::DynToFloat),
            (None, Some(D::BigInt)) | (None, Some(D::Decimal)) | (None, None) | (Some(_), None) => {
                None
            }
        };
        if let Some(conv) = conv {
            let result_ty = crate::ssa::verify::convert_result_ty(conv);
            let converted = self.emit(SsaOp::Convert { operand: v, conv }, result_ty);
            return Ok(self.narrow_to(converted, node_ty));
        }
        Ok(self.emit(SsaOp::Cast { operand: v }, ty))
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
