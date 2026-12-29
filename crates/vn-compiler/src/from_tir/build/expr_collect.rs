use super::context::{Builder, Result};
use crate::ssa::ir::Value;
use vn_tir::TirExpr;
use vn_tir::{BackendTy, DynReason};
use vn_types::mir::{MirTy, RefShape};
use vn_types::ssa::SsaOp;

const ARRAY_CHUNK: usize = 64;

impl<'m> Builder<'m> {
    pub(super) fn lower_array_lit(
        &mut self,
        els: &[vn_tir::TirArrayEl],
        ty: BackendTy,
    ) -> Result<Value> {
        let any_spread = els
            .iter()
            .any(|el| matches!(el, vn_tir::TirArrayEl::Spread(_)));
        let mut chunks = els.chunks(ARRAY_CHUNK);
        let first = chunks.next().unwrap_or(&[]);
        let mut array = self.build_array_chunk(first, ty, any_spread)?;
        for chunk in chunks {
            if any_spread {
                let mut parts = vec![vn_types::ssa::SsaSpread {
                    value: array,
                    spread: true,
                }];
                parts.extend(self.array_chunk_parts(chunk, ty)?);
                let storage = self.array_storage(ty);
                array = self.emit(
                    SsaOp::BuildArraySpread {
                        elements: parts,
                        storage,
                    },
                    ty,
                );
            } else {
                for el in chunk {
                    let value = self.array_element(el, ty, 0)?;
                    self.emit_effect(SsaOp::ArrayPush { array, value });
                }
            }
        }
        Ok(array)
    }

    fn array_element(
        &mut self,
        el: &vn_tir::TirArrayEl,
        array: BackendTy,
        at: usize,
    ) -> Result<Value> {
        match el {
            vn_tir::TirArrayEl::Expr(x) => {
                let value = self.lower_expr(x)?;
                Ok(match array {
                    BackendTy::Array(element, _) if self.tir.types.contains(element) => {
                        let element = self.tir.types.get(element);
                        self.widen_for(value, x.ty, element)
                    }
                    BackendTy::Tuple(list) => {
                        match self.tir.types.get_list(list).get(at).copied() {
                            Some(dest) => self.widen_for(value, x.ty, dest),
                            None => value,
                        }
                    }
                    BackendTy::Literal(_)
                    | BackendTy::Unique(..)
                    | BackendTy::Num(_)
                    | BackendTy::Bool
                    | BackendTy::Char
                    | BackendTy::Str
                    | BackendTy::Bytes
                    | BackendTy::Decimal
                    | BackendTy::BigInt
                    | BackendTy::Array(..)
                    | BackendTy::Map(..)
                    | BackendTy::Set(_)
                    | BackendTy::Range(_)
                    | BackendTy::ClassObject(_)
                    | BackendTy::GeneratorCursor(_)
                    | BackendTy::AsyncGeneratorCursor(_)
                    | BackendTy::Task(_)
                    | BackendTy::TaskHandle(_)
                    | BackendTy::Class(..)
                    | BackendTy::Record(_)
                    | BackendTy::Enum(..)
                    | BackendTy::Fn(_)
                    | BackendTy::Nullable(_)
                    | BackendTy::Void
                    | BackendTy::Never
                    | BackendTy::Dynamic(_) => value,
                })
            }
            vn_tir::TirArrayEl::Spread(x) => self.lower_expr(x),
            vn_tir::TirArrayEl::Hole => {
                Ok(self.emit(SsaOp::ConstNull, BackendTy::Dynamic(DynReason::Boxed)))
            }
        }
    }

    fn array_chunk_parts(
        &mut self,
        chunk: &[vn_tir::TirArrayEl],
        array: BackendTy,
    ) -> Result<Vec<vn_types::ssa::SsaSpread<Value>>> {
        chunk
            .iter()
            .enumerate()
            .map(|(at, el)| {
                Ok(vn_types::ssa::SsaSpread {
                    value: self.array_element(el, array, at)?,
                    spread: matches!(el, vn_tir::TirArrayEl::Spread(_)),
                })
            })
            .collect()
    }

    fn build_array_chunk(
        &mut self,
        chunk: &[vn_tir::TirArrayEl],
        ty: BackendTy,
        spread: bool,
    ) -> Result<Value> {
        if spread {
            let parts = self.array_chunk_parts(chunk, ty)?;
            let storage = self.array_storage(ty);
            Ok(self.emit(
                SsaOp::BuildArraySpread {
                    elements: parts,
                    storage,
                },
                ty,
            ))
        } else {
            let elements = chunk
                .iter()
                .enumerate()
                .map(|(at, el)| self.array_element(el, ty, at))
                .collect::<Result<Vec<_>>>()?;
            let storage = self.array_storage(ty);
            Ok(self.emit(SsaOp::BuildArray { elements, storage }, ty))
        }
    }

    pub(super) fn array_storage(&self, ty: BackendTy) -> vn_core::ArrayStorage {
        match crate::mir::mir_ty(ty, &self.tir.types, |id| self.tir.types.is_plain_enum(id)) {
            MirTy::Ref {
                shape: RefShape::Array(held),
                ..
            } => held.storage,
            MirTy::Ref { .. }
            | MirTy::Int(_)
            | MirTy::Float(_)
            | MirTy::Bool
            | MirTy::Char
            | MirTy::Variant
            | MirTy::Text { .. }
            | MirTy::View(_)
            | MirTy::Optional(_)
            | MirTy::Boxed => vn_core::ArrayStorage::Boxed,
        }
    }

    pub(super) fn remember_number(&mut self, value: Value, ty: BackendTy) -> Result<Value> {
        if ty.remembers_its_type() && matches!(ty, BackendTy::Num(_)) {
            self.remember_type(value, ty)
        } else {
            Ok(value)
        }
    }

    pub(super) fn lower_tuple_lit(&mut self, xs: &[TirExpr], ty: BackendTy) -> Result<Value> {
        let mut vals = Vec::with_capacity(xs.len());
        let held: Vec<BackendTy> = ty
            .tuple_list()
            .map(|list| self.tir.types.get_list(list).to_vec())
            .unwrap_or_default();
        for (at, x) in xs.iter().enumerate() {
            let value = self.lower_expr(x)?;
            let widens = held.get(at).is_some_and(|slot| slot.is_tagged_place());
            vals.push(if widens {
                self.widen_for(value, x.ty, held[at])
            } else if x.ty.remembers_its_type() {
                self.remember_type(value, x.ty)?
            } else {
                value
            });
        }
        Ok(self.emit(SsaOp::BuildTuple { elements: vals }, ty))
    }

    pub(super) fn lower_object_lit(
        &mut self,
        entries: &[vn_tir::TirObjectEntry],
        ty: BackendTy,
    ) -> Result<Value> {
        if matches!(ty, BackendTy::Map(..)) {
            return Err(crate::OptError::Unsupported(
                "from_tir: an object literal never builds a Map: use `new Map([(k, v)])`",
            ));
        }
        let mut pairs = Vec::with_capacity(entries.len());
        for vn_tir::TirObjectEntry { name, value } in entries {
            let v = self.lower_expr(value)?;
            let v = match self.record_field_ty(ty, name) {
                Some(dest) => self.widen_for(v, value.ty, dest),
                None => v,
            };
            pairs.push((name.clone(), v));
        }
        Ok(self.emit(SsaOp::BuildObject { pairs }, ty))
    }

    fn record_field_ty(&self, record: BackendTy, name: &str) -> Option<BackendTy> {
        let BackendTy::Record(id) = record else {
            return None;
        };
        if !self.tir.types.contains_shape(id) {
            return None;
        }
        self.tir
            .types
            .get_shape(id)
            .iter()
            .find(|field| &*field.name == name)
            .map(|field| field.ty)
    }

    pub(super) fn lower_assign_expr(&mut self, target: &TirExpr, value: &TirExpr) -> Result<Value> {
        let v = self.lower_expr(value)?;
        let v = self.widen_for(v, value.ty, target.ty);
        self.lower_assign(target, v)?;
        Ok(v)
    }
}
