use super::context::{Builder, Result};
use crate::ssa::ir::{SsaVar, Terminator, Value};
use crate::OptError;
use vn_tir::{BackendTy, DynReason};
use vn_tir::{Resolution, TirExpr, TirExprKind};
use vn_types::ssa::SsaOp;

fn is_concrete_value(ty: BackendTy) -> bool {
    matches!(
        ty,
        BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Class(_)
            | BackendTy::Enum(_)
            | BackendTy::Fn(_)
            | BackendTy::Array(_)
            | BackendTy::Tuple(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
    )
}

impl<'m> Builder<'m> {
    pub(super) fn lower_assign(&mut self, target: &TirExpr, value: Value) -> Result<()> {
        match &target.kind {
            TirExprKind::Var => match &target.res {
                Resolution::Local(id) => {
                    let var = self.local_var(id.0);
                    let value = match self.var_ty.get(&var).copied() {
                        Some(declared) => self.coerce(value, declared),
                        None => value,
                    };
                    self.store_var(var, value);
                }
                Resolution::Param(i) => {
                    let var = self.inlined_param_var(*i).unwrap_or(SsaVar::Param(*i));
                    let declared = match var {
                        SsaVar::Param(_) => self
                            .self_fn
                            .and_then(|f| self.tir.function(f))
                            .and_then(|tf| tf.params.get(*i as usize).copied()),
                        _ => None,
                    };
                    let value = match declared {
                        Some(declared) if is_concrete_value(self.value_ty(value)) => {
                            self.coerce(value, declared.non_nullable(&self.tir.types))
                        }
                        Some(declared) => self.coerce(value, declared),
                        None => value,
                    };
                    self.store_var(var, value);
                }
                Resolution::Upvalue(uv) => {
                    self.store_upvalue(*uv, value);
                }
                Resolution::ByName { name, .. } => {
                    self.emit_effect(SsaOp::StoreGlobal {
                        name: name.clone(),
                        value,
                    });
                }
                Resolution::GlobalSlot(n) => {
                    self.emit_effect(SsaOp::StoreGlobalIdx { slot: *n, value });
                }
                Resolution::None
                | Resolution::NativeGlobal(_)
                | Resolution::ModuleSlot { .. }
                | Resolution::FieldSlot(_)
                | Resolution::StaticField(_)
                | Resolution::InterfaceMember(_)
                | Resolution::RecordSlot(_)
                | Resolution::VtableSlot(_)
                | Resolution::DirectFn(_)
                | Resolution::Intrinsic(_)
                | Resolution::NativeOp(_)
                | Resolution::NativeDecode { .. }
                | Resolution::EnumVariant { .. } => {
                    return Err(OptError::Unsupported("from_tir: assign target var"))
                }
            },
            TirExprKind::Field { object, name } => {
                let obj = self.lower_expr(object)?;
                let kind = match &target.res {
                    Resolution::FieldSlot(slot) => match self.field_access(object.ty, *slot) {
                        Some((offset, access)) => SsaOp::SetFixedField {
                            object: obj,
                            value,
                            slot: *slot,
                            offset,
                            access,
                        },
                        None => SsaOp::SetProperty {
                            object: obj,
                            name: name.clone(),
                            value,
                        },
                    },
                    Resolution::StaticField(slot) => SsaOp::SetFixedField {
                        object: obj,
                        value,
                        slot: *slot,
                        offset: 0,
                        access: vn_core::FieldAccess::Slot,
                    },
                    Resolution::RecordSlot(slot) => SsaOp::SetFixedField {
                        object: obj,
                        value,
                        slot: *slot,
                        offset: 0,
                        access: vn_core::FieldAccess::Record(target.ty.field_kind(&self.tir.types)),
                    },
                    Resolution::InterfaceMember(selector) => SsaOp::InterfaceSet {
                        object: obj,
                        value,
                        selector: *selector,
                    },
                    Resolution::None
                    | Resolution::Local(_)
                    | Resolution::Param(_)
                    | Resolution::Upvalue(_)
                    | Resolution::GlobalSlot(_)
                    | Resolution::NativeGlobal(_)
                    | Resolution::ModuleSlot { .. }
                    | Resolution::VtableSlot(_)
                    | Resolution::DirectFn(_)
                    | Resolution::Intrinsic(_)
                    | Resolution::NativeOp(_)
                    | Resolution::NativeDecode { .. }
                    | Resolution::EnumVariant { .. }
                    | Resolution::ByName { .. } => SsaOp::SetProperty {
                        object: obj,
                        name: name.clone(),
                        value,
                    },
                };
                self.emit_effect(kind);
            }
            TirExprKind::Index { object, index } => {
                let obj = self.lower_expr(object)?;
                let idx = self.lower_expr(index)?;
                let kind = if matches!(object.ty, vn_tir::BackendTy::Bytes)
                    && matches!(self.value_ty(idx), BackendTy::INT | BackendTy::Dynamic(_))
                {
                    SsaOp::BytesSetIndex {
                        object: obj,
                        index: idx,
                        value,
                    }
                } else if matches!(self.value_ty(obj), BackendTy::Array(_)) {
                    SsaOp::ArraySetIndex {
                        object: obj,
                        index: idx,
                        value,
                    }
                } else if matches!(self.value_ty(obj), BackendTy::Map(..)) {
                    SsaOp::MapSetIndex {
                        object: obj,
                        index: idx,
                        value,
                    }
                } else {
                    SsaOp::SetIndex {
                        object: obj,
                        index: idx,
                        value,
                    }
                };
                self.emit_effect(kind);
            }
            TirExprKind::IntLit(_)
            | TirExprKind::FloatLit(_)
            | TirExprKind::BoolLit(_)
            | TirExprKind::StrLit(_)
            | TirExprKind::CharLit(_)
            | TirExprKind::NullLit
            | TirExprKind::Binary { .. }
            | TirExprKind::Unary { .. }
            | TirExprKind::Call { .. }
            | TirExprKind::MethodCall { .. }
            | TirExprKind::Assign { .. }
            | TirExprKind::ArrayLit(_)
            | TirExprKind::TupleLit(_)
            | TirExprKind::ObjectLit { .. }
            | TirExprKind::Await { .. }
            | TirExprKind::Yield { .. }
            | TirExprKind::Discriminant { .. }
            | TirExprKind::VariantName { .. }
            | TirExprKind::VariantPayload { .. }
            | TirExprKind::TypeTest { .. }
            | TirExprKind::DynamicTypeTest { .. }
            | TirExprKind::ShapeTest { .. }
            | TirExprKind::Cast { .. }
            | TirExprKind::Checked { .. }
            | TirExprKind::Closure { .. }
            | TirExprKind::New { .. }
            | TirExprKind::MakeVariant { .. }
            | TirExprKind::Select { .. }
            | TirExprKind::Seq { .. }
            | TirExprKind::ObjectKeys { .. }
            | TirExprKind::Length { .. }
            | TirExprKind::SuperCall { .. }
            | TirExprKind::SuperMethodCall { .. }
            | TirExprKind::SuperField { .. }
            | TirExprKind::DecimalLit(_)
            | TirExprKind::BigIntLit(_)
            | TirExprKind::RangeLit { .. }
            | TirExprKind::TypeArgs(_)
            | TirExprKind::ObjectRest { .. }
            | TirExprKind::ExtensionCall { .. }
            | TirExprKind::BindExtension { .. } => {
                return Err(OptError::Unsupported("from_tir: assign target"))
            }
        }
        Ok(())
    }

    pub(super) fn store_var(&mut self, var: SsaVar, value: Value) {
        if self.pinned.contains(&var) {
            self.var_ty.insert(var, self.value_ty(value));
            self.emit_effect(SsaOp::StoreCaptured { var, value });
        } else {
            let cur = self.current;
            self.write_var(var, cur, value);
        }
    }

    pub(super) fn load_var(&mut self, var: SsaVar, ty: BackendTy) -> Result<Value> {
        if self.pinned.contains(&var) {
            let ty = self.var_ty.get(&var).copied().unwrap_or(ty);
            Ok(self.emit(SsaOp::LoadCaptured { var }, ty))
        } else {
            self.read_var(var, self.current)
        }
    }

    pub(super) fn narrow_to_read(&mut self, value: Value, ty: BackendTy) -> Value {
        if ty == BackendTy::Bool && self.value_ty(value) != BackendTy::Bool {
            return self.emit(
                SsaOp::Convert {
                    operand: value,
                    conv: vn_core::ValueConv::ExpectBool,
                },
                BackendTy::Bool,
            );
        }
        match ty.representation() {
            BackendTy::Num(_) | BackendTy::Str | BackendTy::Char => self.coerce(value, ty),
            BackendTy::Literal(_)
            | BackendTy::Bool
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(_)
            | BackendTy::Record(_)
            | BackendTy::Enum(_)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => value,
        }
    }

    pub(super) fn lower_var(&mut self, res: &Resolution, ty: BackendTy) -> Result<Value> {
        match res {
            Resolution::Local(id) => self.load_var(self.local_var(id.0), ty),
            Resolution::Param(i) => {
                if let Some(var) = self.inlined_param_var(*i) {
                    return self.load_var(var, ty);
                }
                if let Some(frame) = self.inlining.last()
                    && let Some(&arg_v) = frame.params.get(*i as usize)
                {
                    return Ok(arg_v);
                }
                self.load_var(SsaVar::Param(*i), ty)
            }
            Resolution::Upvalue(uv) => self.load_upvalue(*uv, ty),
            Resolution::GlobalSlot(n) => Ok(self.emit(SsaOp::LoadGlobalIdx(*n), ty)),
            Resolution::NativeGlobal(n) => {
                Ok(self.emit(SsaOp::LoadNativeGlobalIdx(*n), native_global_ty(*n)))
            }
            Resolution::ModuleSlot { .. } => Err(OptError::Unsupported("from_tir: module slot")),
            Resolution::ByName { name, .. } => Ok(self.emit(SsaOp::LoadGlobal(name.clone()), ty)),
            Resolution::DirectFn(f) => {
                let name = self
                    .tir
                    .function(*f)
                    .map(|tf| tf.name.clone())
                    .ok_or(OptError::Unsupported("from_tir: DirectFn var out of range"))?;
                Ok(self.emit(self.global_load(&name), ty))
            }
            Resolution::None => match self.inlining.last().and_then(|frame| frame.this) {
                Some(this) => Ok(this),
                None => Ok(self.emit(SsaOp::This, ty)),
            },
            Resolution::FieldSlot(_)
            | Resolution::StaticField(_)
            | Resolution::InterfaceMember(_)
            | Resolution::RecordSlot(_)
            | Resolution::VtableSlot(_)
            | Resolution::Intrinsic(_)
            | Resolution::NativeOp(_)
            | Resolution::NativeDecode { .. }
            | Resolution::EnumVariant { .. } => {
                Err(OptError::Unsupported("from_tir: var resolution"))
            }
        }
    }

    pub(super) fn lower_select(
        &mut self,
        cond: Value,
        then_val: &TirExpr,
        else_val: &TirExpr,
        ty: BackendTy,
    ) -> Result<Value> {
        let then_blk = self.new_block();
        let else_blk = self.new_block();
        let join = self.new_block();
        let from = self.current;
        self.set_term(Terminator::Branch {
            cond,
            then_blk,
            then_args: vec![],
            else_blk,
            else_args: vec![],
        });
        self.add_pred(then_blk, from);
        self.add_pred(else_blk, from);
        self.seal_block(then_blk);
        self.seal_block(else_blk);

        let phi = self.add_block_param(join, ty);

        self.current = then_blk;
        let tv = self.lower_expr(then_val)?;
        let tv = self.coerce(tv, ty);
        let tfrom = self.current;
        self.set_term(Terminator::Jump {
            target: join,
            args: vec![tv],
        });
        self.add_pred(join, tfrom);

        self.current = else_blk;
        let ev = self.lower_expr(else_val)?;
        let ev = self.coerce(ev, ty);
        let efrom = self.current;
        self.set_term(Terminator::Jump {
            target: join,
            args: vec![ev],
        });
        self.add_pred(join, efrom);

        self.seal_block(join);
        self.current = join;
        Ok(phi)
    }
}

fn native_global_ty(index: u32) -> BackendTy {
    use vn_core::abi::{NativeValue, NATIVE_GLOBALS};
    match NATIVE_GLOBALS.get(index as usize).map(|g| g.value) {
        Some(NativeValue::Float) => BackendTy::FLOAT,
        Some(NativeValue::Class | NativeValue::Function) | None => {
            BackendTy::Dynamic(DynReason::Runtime)
        }
    }
}
