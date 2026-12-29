use super::context::{Builder, Result};
use crate::ssa::ir::Value;
use crate::OptError;
use vn_tir::BackendTy;
use vn_tir::{Resolution, TirExpr, TirExprKind};
use vn_types::ssa::SsaOp;

impl<'m> Builder<'m> {
    pub(super) fn lower_field(
        &mut self,
        object: &TirExpr,
        name: &std::sync::Arc<str>,
        res: &Resolution,
        ty: BackendTy,
    ) -> Result<Value> {
        if let Resolution::EnumVariant { enum_id, tag } = res {
            return self.lower_variant_constant(*enum_id, *tag);
        }
        let obj = self.lower_expr(object)?;
        let kind = match res {
            Resolution::FieldSlot(slot) => match self.field_access(object.ty, *slot) {
                Some((offset, access)) => SsaOp::GetFixedField {
                    object: obj,
                    slot: *slot,
                    offset,
                    access,
                },
                None => SsaOp::GetProperty {
                    object: obj,
                    name: name.clone(),
                },
            },
            Resolution::StaticField(slot) => SsaOp::GetFixedField {
                object: obj,
                slot: *slot,
                offset: 0,
                access: vn_core::FieldAccess::Slot,
            },
            Resolution::RecordSlot(slot) => SsaOp::GetFixedField {
                object: obj,
                slot: *slot,
                offset: 0,
                access: vn_core::FieldAccess::Record(ty.field_kind(&self.tir.types)),
            },
            Resolution::VtableSlot(slot) => SsaOp::GetSlotMethod {
                object: obj,
                slot: *slot,
            },
            Resolution::InterfaceMember(selector) => SsaOp::InterfaceGet {
                object: obj,
                selector: *selector,
            },
            Resolution::None
            | Resolution::Local(_)
            | Resolution::Param(_)
            | Resolution::Upvalue(_)
            | Resolution::GlobalSlot(_)
            | Resolution::NativeGlobal(_)
            | Resolution::ModuleSlot { .. }
            | Resolution::DirectFn(_)
            | Resolution::Intrinsic(_)
            | Resolution::NativeOp(_)
            | Resolution::NativeDecode { .. }
            | Resolution::EnumVariant { .. }
            | Resolution::ByName { .. } => SsaOp::GetProperty {
                object: obj,
                name: name.clone(),
            },
        };
        Ok(self.emit(kind, ty))
    }

    fn lower_variant_constant(&mut self, enum_id: vn_tir::EnumId, tag: i64) -> Result<Value> {
        let unsupported = || OptError::Unsupported("from_tir: variant constant without a slot");
        let info = self.tir.enum_info(enum_id).ok_or_else(unsupported)?;
        let global = info
            .variant_at(tag)
            .map(|variant| vn_tir::variant_global(enum_id, &variant.name))
            .ok_or_else(unsupported)?;
        let slot = self.gslot(&global).ok_or_else(unsupported)?;
        Ok(self.emit(SsaOp::LoadGlobalIdx(slot), BackendTy::enumeration(enum_id)))
    }

    pub(super) fn lower_length(&mut self, operand: &TirExpr, ty: BackendTy) -> Result<Value> {
        let obj = self.lower_expr(operand)?;
        if matches!(
            operand.ty.non_nullable(&self.tir.types),
            vn_tir::BackendTy::Bytes
        ) {
            return Ok(self.emit(SsaOp::BytesLength { operand: obj }, ty));
        }
        let value_ty = self.value_ty(obj);
        let inner = if let BackendTy::Nullable(id) = value_ty {
            self.tir.types.get(id)
        } else {
            value_ty
        };
        let kind = match inner {
            BackendTy::Unique(..) | BackendTy::Literal(vn_core::TypeLiteral::Str(_)) => {
                SsaOp::StrLength { operand: obj }
            }
            BackendTy::Str => SsaOp::StrLength { operand: obj },
            BackendTy::Array(..) | BackendTy::Tuple(_) => SsaOp::ArrayLength { operand: obj },
            BackendTy::Literal(
                vn_core::TypeLiteral::Int(_)
                | vn_core::TypeLiteral::Bool(_)
                | vn_core::TypeLiteral::Char(_),
            )
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Bytes
            | BackendTy::Enum(..)
            | BackendTy::Fn(_)
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Nullable(_) => SsaOp::GetProperty {
                object: obj,
                name: std::sync::Arc::from(vn_core::MemberKey::Length.name()),
            },
        };
        Ok(self.emit(kind, ty))
    }

    fn tuple_slot(&self, object: BackendTy, index: &TirExpr) -> Option<u16> {
        let BackendTy::Tuple(elements) = object else {
            return None;
        };
        let TirExprKind::IntLit(at) = &index.kind else {
            return None;
        };
        let slot = u16::try_from(*at).ok()?;
        (usize::from(slot) < self.tir.types.get_list(elements).len()).then_some(slot)
    }

    pub(super) fn lower_index(
        &mut self,
        object: &TirExpr,
        index: &TirExpr,
        ty: BackendTy,
    ) -> Result<Value> {
        let obj = self.lower_expr(object)?;
        if let Some(slot) = self.tuple_slot(object.ty, index) {
            return Ok(self.emit(
                SsaOp::GetFixedField {
                    object: obj,
                    slot,
                    offset: 0,
                    access: vn_core::FieldAccess::Tuple(ty.field_kind(&self.tir.types)),
                },
                ty,
            ));
        }
        let idx = self.lower_expr(index)?;
        let kind = if self.value_ty(obj) == BackendTy::Str && self.value_ty(idx) == BackendTy::INT {
            SsaOp::CallNativeOp {
                object: obj,
                args: vec![idx],
                op_id: vn_core::runtime_ops::RuntimeOp::StrIndex.id(),
            }
        } else if matches!(object.ty, vn_tir::BackendTy::Bytes)
            && matches!(self.value_ty(idx), BackendTy::INT | BackendTy::Dynamic(_))
        {
            SsaOp::BytesGetIndex {
                object: obj,
                index: idx,
            }
        } else if matches!(
            self.value_ty(obj),
            BackendTy::Array(..) | BackendTy::Tuple(_)
        ) || matches!(object.ty, BackendTy::Array(..) | BackendTy::Tuple(_))
        {
            SsaOp::ArrayGetIndex {
                object: obj,
                index: idx,
            }
        } else if matches!(self.value_ty(obj), BackendTy::Map(..)) {
            SsaOp::MapGetIndex {
                object: obj,
                index: idx,
            }
        } else {
            SsaOp::GetIndex {
                object: obj,
                index: idx,
            }
        };
        Ok(self.emit(kind, ty))
    }
}
