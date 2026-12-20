use super::context::{Builder, Result};
use crate::ssa::ir::Value;
use vn_core::BinOp;
use vn_tir::BackendTy;
use vn_tir::{TirExpr, TirUnOp};
use vn_types::ssa::SsaOp;

impl<'m> Builder<'m> {
    pub(super) fn lower_unary(
        &mut self,
        op: TirUnOp,
        operand: &TirExpr,
        ty: BackendTy,
    ) -> Result<Value> {
        let v = self.lower_expr(operand)?;
        match op {
            TirUnOp::IsNull => match self.value_ty(v) {
                BackendTy::Unique(..)
                | BackendTy::Literal(_)
                | BackendTy::Num(_)
                | BackendTy::Bool => Ok(self.emit(SsaOp::ConstBool(false), BackendTy::Bool)),
                BackendTy::Str
                | BackendTy::Char
                | BackendTy::Bytes
                | BackendTy::Enum(..)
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
                | BackendTy::Task(_)
                | BackendTy::GeneratorCursor(_)
                | BackendTy::AsyncGeneratorCursor(_)
                | BackendTy::ClassObject(_)
                | BackendTy::TaskHandle(_)
                | BackendTy::Tuple(_)
                | BackendTy::Class(..)
                | BackendTy::Record(_)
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
                let slot = self.slot_kind(self.value_ty(bits));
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
                let ty_slot = self.slot_kind(ty);
                let lhs_slot = self.slot_kind(self.value_ty(v));
                let rhs_slot = self.slot_kind(self.value_ty(mask));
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
                let slot = self.slot_kind(self.value_ty(v));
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
            BackendTy::Unique(..) | BackendTy::Literal(_) => None,
            BackendTy::Num(_)
            | BackendTy::Str
            | BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(..) => Some(self.emit(SsaOp::ConstBool(true), BackendTy::Bool)),
            BackendTy::Nullable(inner) => match self.tir.types.get(inner) {
                BackendTy::Unique(..) | BackendTy::Literal(_) => None,
                BackendTy::Num(_)
                | BackendTy::Str
                | BackendTy::Array(_)
                | BackendTy::Map(..)
                | BackendTy::Set(_)
                | BackendTy::Range(_)
                | BackendTy::Task(_)
                | BackendTy::GeneratorCursor(_)
                | BackendTy::AsyncGeneratorCursor(_)
                | BackendTy::ClassObject(_)
                | BackendTy::TaskHandle(_)
                | BackendTy::Tuple(_)
                | BackendTy::Class(..) => {
                    let absent = self.emit(SsaOp::IsNull { operand: v }, BackendTy::Bool);
                    let slot = self.slot_kind(self.value_ty(absent));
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
                | BackendTy::Enum(..)
                | BackendTy::Record(_)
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
            | BackendTy::Enum(..)
            | BackendTy::Record(_)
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
        if operand.ty.remembers_its_type() && matches!(ty, BackendTy::Dynamic(_)) {
            let stamped = self.remember_type(v, operand.ty)?;
            return Ok(self.emit(SsaOp::Cast { operand: stamped }, ty));
        }
        if ty == BackendTy::Bool {
            if let Some(holds) = self.static_truthiness(v) {
                return Ok(holds);
            }
            let absent_slot = self.slot_kind(self.value_ty(v));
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
            let double_slot = self.slot_kind(self.value_ty(absent));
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
            literal @ BackendTy::Unique(..) | literal @ BackendTy::Literal(_) => {
                super::ops::numeric_domain(literal.representation())
            }
            BackendTy::Num(vn_core::NumKind::Int(_)) => Some(D::Int),
            BackendTy::Num(vn_core::NumKind::Float(_)) => Some(D::Float),
            BackendTy::Bool
            | BackendTy::Str
            | BackendTy::Char
            | BackendTy::Bytes
            | BackendTy::Enum(..)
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
            | BackendTy::Task(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(..)
            | BackendTy::Record(_)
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
