use super::context::{Builder, Result};
use crate::ssa::ir::Value;
use vn_tir::TirExpr;
use vn_tir::TirExprKind;
use vn_tir::{BackendTy, DynReason};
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
                array = self.emit(SsaOp::BuildArraySpread { elements: parts }, ty);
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
                    BackendTy::Array(element) if self.tir.types.contains(element) => {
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
                    | BackendTy::Array(_)
                    | BackendTy::Map(..)
                    | BackendTy::Set(_)
                    | BackendTy::Range(_)
                    | BackendTy::ClassObject(_)
                    | BackendTy::Generator(_)
                    | BackendTy::AsyncGenerator(_)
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
            Ok(self.emit(SsaOp::BuildArraySpread { elements: parts }, ty))
        } else {
            let elements = chunk
                .iter()
                .enumerate()
                .map(|(at, el)| self.array_element(el, ty, at))
                .collect::<Result<Vec<_>>>()?;
            let storage = self.array_storage(ty, &elements);
            Ok(self.emit(SsaOp::BuildArray { elements, storage }, ty))
        }
    }

    pub(super) fn adopt_element_storage(&mut self, e: &TirExpr, value: Value) -> Value {
        let spreads = if let TirExprKind::ArrayLit(elements) = &e.kind {
            elements
                .iter()
                .any(|el| matches!(el, vn_tir::TirArrayEl::Spread(_)))
        } else {
            false
        };
        let builds_outside_a_literal = spreads
            || matches!(
                e.kind,
                TirExprKind::Call { .. }
                    | TirExprKind::MethodCall { .. }
                    | TirExprKind::ExtensionCall { .. }
                    | TirExprKind::SuperMethodCall { .. }
                    | TirExprKind::Await { .. }
                    | TirExprKind::Checked { .. }
            );
        if !builds_outside_a_literal {
            return value;
        }
        let ty = e.ty.representation();
        let Some(storage) = self.narrow_element_storage(ty) else {
            return value;
        };
        let bits = self.emit(SsaOp::ConstInt(i64::from(storage.bits())), BackendTy::INT);
        self.emit(
            SsaOp::CallNativeOp {
                object: value,
                args: vec![bits],
                op_id: vn_core::runtime_ops::RuntimeOp::AdoptElements.id(),
            },
            self.value_ty(value),
        )
    }

    fn narrow_element_storage(&self, ty: BackendTy) -> Option<vn_core::ArrayStorage> {
        let array = if let BackendTy::Nullable(id) = ty {
            self.tir
                .types
                .contains(id)
                .then(|| self.tir.types.get(id))?
        } else {
            ty
        };
        let BackendTy::Array(element) = array else {
            return None;
        };
        let BackendTy::Num(kind) = self
            .tir
            .types
            .contains(element)
            .then(|| self.tir.types.get(element))?
        else {
            return None;
        };
        let storage = vn_core::ArrayStorage::of_num(kind);
        storage.is_narrow().then_some(storage)
    }

    pub(super) fn array_storage(&self, ty: BackendTy, elements: &[Value]) -> vn_core::ArrayStorage {
        use vn_core::ArrayStorage;
        let BackendTy::Array(element_id) = ty else {
            return ArrayStorage::Boxed;
        };
        if !self.tir.types.contains(element_id) {
            return ArrayStorage::Boxed;
        }
        let element = self.tir.types.get(element_id);
        let exact = elements.iter().all(|e| self.value_ty(*e) == element);
        match element {
            BackendTy::Num(kind) if exact => ArrayStorage::of_num(kind),
            BackendTy::Char if exact => ArrayStorage::Char,
            BackendTy::Bool if exact => ArrayStorage::Bool,
            BackendTy::Class(..)
            | BackendTy::Array(_)
            | BackendTy::Map(_, _)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Tuple(_)
                if exact =>
            {
                ArrayStorage::Ref
            }
            BackendTy::Unique(..)
            | BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Array(_)
            | BackendTy::Map(_, _)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Enum(..)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => ArrayStorage::Boxed,
        }
    }

    pub(super) fn lower_tuple_lit(&mut self, xs: &[TirExpr], ty: BackendTy) -> Result<Value> {
        let mut vals = Vec::with_capacity(xs.len());
        let held: Vec<BackendTy> = match ty {
            BackendTy::Tuple(list) => self.tir.types.get_list(list).to_vec(),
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
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Enum(..)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => Vec::new(),
        };
        for (at, x) in xs.iter().enumerate() {
            let value = self.lower_expr(x)?;
            let value = match held.get(at) {
                Some(dest) => self.widen_for(value, x.ty, *dest),
                None => value,
            };
            vals.push(
                if x.ty.remembers_its_type() && matches!(x.ty, BackendTy::Num(_)) {
                    self.remember_type(value, x.ty)?
                } else {
                    value
                },
            );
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
        let any_spread = entries
            .iter()
            .any(|e| matches!(e, vn_tir::TirObjectEntry::Spread(_)));
        if any_spread {
            let mut parts: Vec<vn_types::ssa::SsaObjectSpreadPart<Value>> =
                Vec::with_capacity(entries.len());
            for entry in entries {
                match entry {
                    vn_tir::TirObjectEntry::Field { name, value } => {
                        let v = self.lower_expr(value)?;
                        let v = match self.record_field_ty(ty, name) {
                            Some(dest) => self.widen_for(v, value.ty, dest),
                            None => v,
                        };
                        parts.push(vn_types::ssa::SsaObjectSpreadPart {
                            key: Some(name.clone()),
                            value: v,
                        });
                    }
                    vn_tir::TirObjectEntry::Spread(x) => {
                        let v = self.lower_expr(x)?;
                        parts.push(vn_types::ssa::SsaObjectSpreadPart {
                            key: None,
                            value: v,
                        });
                    }
                }
            }
            Ok(self.emit(SsaOp::BuildObjectSpread { parts }, ty))
        } else {
            let mut pairs = Vec::with_capacity(entries.len());
            for entry in entries {
                if let vn_tir::TirObjectEntry::Field { name, value } = entry {
                    let v = self.lower_expr(value)?;
                    let v = match self.record_field_ty(ty, name) {
                        Some(dest) => self.widen_for(v, value.ty, dest),
                        None => v,
                    };
                    pairs.push((name.clone(), v));
                }
            }
            Ok(self.emit(SsaOp::BuildObject { pairs }, ty))
        }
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
