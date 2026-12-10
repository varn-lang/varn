use super::context::{Builder, Result};
use crate::from_tir::describe::Describer;
use crate::ssa::ir::Value;
use std::sync::Arc;
use vn_core::runtime_ops::RuntimeOp;
use vn_core::type_desc::Binding;
use vn_core::TypeDesc;
use vn_tir::BackendTy;
use vn_tir::ClassId;
use vn_tir::DynReason;
use vn_tir::TirExprKind;
use vn_types::ssa::SsaOp;

pub(super) fn is_structural(ty: BackendTy) -> bool {
    matches!(
        ty,
        BackendTy::Literal(_)
            | BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Tuple(_)
            | BackendTy::Enum(_)
            | BackendTy::Fn(_)
            | BackendTy::Char
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Record(_)
            | BackendTy::Dynamic(vn_tir::DynReason::Interface(_) | vn_tir::DynReason::Union(_))
    )
}

fn may_hold_an_untyped_container(kind: &TirExprKind) -> bool {
    match kind {
        TirExprKind::ArrayLit(_)
        | TirExprKind::ObjectLit { .. }
        | TirExprKind::Binary { .. }
        | TirExprKind::Call { .. }
        | TirExprKind::MethodCall { .. }
        | TirExprKind::ExtensionCall { .. }
        | TirExprKind::SuperMethodCall { .. }
        | TirExprKind::New { .. }
        | TirExprKind::Await { .. }
        | TirExprKind::Cast { .. }
        | TirExprKind::Checked { .. } => true,
        TirExprKind::IntLit(_)
        | TirExprKind::FloatLit(_)
        | TirExprKind::BoolLit(_)
        | TirExprKind::StrLit(_)
        | TirExprKind::CharLit(_)
        | TirExprKind::NullLit
        | TirExprKind::DecimalLit(_)
        | TirExprKind::BigIntLit(_)
        | TirExprKind::Var
        | TirExprKind::Unary { .. }
        | TirExprKind::Field { .. }
        | TirExprKind::Index { .. }
        | TirExprKind::Assign { .. }
        | TirExprKind::TupleLit(_)
        | TirExprKind::Yield { .. }
        | TirExprKind::Discriminant { .. }
        | TirExprKind::VariantPayload { .. }
        | TirExprKind::TypeTest { .. }
        | TirExprKind::ShapeTest { .. }
        | TirExprKind::DynamicTypeTest { .. }
        | TirExprKind::Closure { .. }
        | TirExprKind::MakeVariant { .. }
        | TirExprKind::Select { .. }
        | TirExprKind::Seq { .. }
        | TirExprKind::ObjectKeys { .. }
        | TirExprKind::Length { .. }
        | TirExprKind::SuperCall { .. }
        | TirExprKind::SuperField { .. }
        | TirExprKind::RangeLit { .. }
        | TirExprKind::ObjectRest { .. }
        | TirExprKind::BindExtension { .. } => false,
    }
}

impl<'m> Builder<'m> {
    pub(super) fn lower_conform(
        &mut self,
        v: Value,
        node_ty: BackendTy,
        ty: BackendTy,
        kind: vn_tir::CheckKind,
    ) -> Result<Value> {
        let op = match kind {
            vn_tir::CheckKind::Conform => vn_core::runtime_ops::RuntimeOp::Conform,
            vn_tir::CheckKind::Decode => vn_core::runtime_ops::RuntimeOp::Decode,
        };
        self.lower_conform_op(v, node_ty, ty, op.id())
    }

    pub(super) fn reify_container(&mut self, e: &vn_tir::TirExpr, value: Value) -> Result<Value> {
        if !may_hold_an_untyped_container(&e.kind) {
            return Ok(value);
        }
        self.reify_as(e.ty.representation(), value)
    }

    pub(super) fn reify_as(&mut self, mut ty: BackendTy, value: Value) -> Result<Value> {
        if let BackendTy::Nullable(inner) = ty
            && self.tir.types.contains(inner)
        {
            ty = self.tir.types.get(inner);
        }
        let opaque = |id| {
            self.tir.types.contains(id)
                && self.tir.types.get(id) == BackendTy::Dynamic(DynReason::Opaque)
        };
        let claimed = match ty {
            BackendTy::Array(el) | BackendTy::Set(el) => !opaque(el),
            BackendTy::Map(key, val) => !opaque(key) && !opaque(val),
            BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Class(_)
            | BackendTy::Tuple(_)
            | BackendTy::Enum(_)
            | BackendTy::Record(_)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => false,
        };
        if !claimed {
            return Ok(value);
        }
        let held = self.value_ty(value);
        let mut describer = Describer::within(self.tir, self.receiver_class());
        let desc = describer.describe(ty)?;
        let (op, receiver) = if describer.uses_receiver {
            (RuntimeOp::ReifyIn, Some(self.this_value()))
        } else {
            (RuntimeOp::Reify, None)
        };
        Ok(self.call_typed_op(
            value,
            &desc,
            &describer.witnesses,
            receiver.as_slice(),
            held,
            op.id(),
        ))
    }

    pub(super) fn lower_conform_op(
        &mut self,
        v: Value,
        node_ty: BackendTy,
        ty: BackendTy,
        op_id: u64,
    ) -> Result<Value> {
        let mut describer = Describer::new(self.tir);
        let desc = describer.describe(node_ty)?;
        Ok(self.call_typed_op(v, &desc, &describer.witnesses, &[], ty, op_id))
    }

    fn call_typed_op(
        &mut self,
        v: Value,
        desc: &TypeDesc,
        witnesses: &[Arc<str>],
        leading: &[Value],
        ty: BackendTy,
        op_id: u64,
    ) -> Value {
        let text = self.emit(SsaOp::ConstStr(Arc::from(desc.encode())), BackendTy::Str);
        let mut args = vec![text];
        args.extend_from_slice(leading);
        for name in witnesses {
            args.push(self.emit(
                self.global_load(name),
                BackendTy::Dynamic(DynReason::Runtime),
            ));
        }
        let checked = self.emit(
            SsaOp::CallNativeOp {
                object: v,
                args,
                op_id,
            },
            BackendTy::Dynamic(DynReason::Boxed),
        );
        self.emit(SsaOp::Cast { operand: checked }, ty)
    }

    fn this_value(&mut self) -> Value {
        match self.inlining.last().and_then(|frame| frame.this) {
            Some(this) => this,
            None => self.emit(SsaOp::This, BackendTy::Dynamic(DynReason::Runtime)),
        }
    }

    fn receiver_class(&self) -> Option<Arc<str>> {
        match self.inlining.last() {
            Some(frame) => frame
                .this
                .and_then(|_| owner_of(self.tir, |func| func == frame.func)),
            None => self.member_of.clone(),
        }
    }

    pub(super) fn instantiate(
        &mut self,
        instance: Value,
        class_value: Value,
        class: ClassId,
        type_args: &[BackendTy],
    ) -> Result<()> {
        let mut describer = Describer::within(self.tir, self.receiver_class());
        let mut bindings = Vec::new();
        let mut depth = 0;
        let mut current = Some(class);
        let mut args: Vec<BackendTy> = type_args.to_vec();
        while let Some(id) = current
            && depth as usize <= self.tir.classes.len()
            && let Some(info) = self.tir.class(id)
        {
            let described: Vec<TypeDesc> = args
                .iter()
                .map(|arg| describer.describe(*arg))
                .collect::<Result<_>>()?;
            if !described.is_empty() {
                bindings.push(Binding {
                    owner: depth,
                    args: described.clone(),
                });
                describer.substitutions.push((info.name.clone(), described));
            }
            args = info.parent_args.clone();
            current = info.parent;
            depth += 1;
        }
        if bindings.is_empty() {
            return Ok(());
        }
        let receiver = if describer.uses_receiver {
            self.this_value()
        } else {
            self.emit(SsaOp::ConstNull, BackendTy::Dynamic(DynReason::Boxed))
        };
        self.call_typed_op(
            instance,
            &TypeDesc::Instance(bindings),
            &describer.witnesses,
            &[receiver, class_value],
            BackendTy::Dynamic(DynReason::Boxed),
            RuntimeOp::Instantiate.id(),
        );
        Ok(())
    }
}

pub(super) fn owner_of(
    tir: &vn_tir::TirModule,
    is_it: impl Fn(vn_tir::FnId) -> bool,
) -> Option<Arc<str>> {
    tir.class_defs
        .iter()
        .find(|def| {
            def.methods.iter().any(|m| !m.is_static && is_it(m.func))
                || def.accessors.iter().any(|a| !a.is_static && is_it(a.func))
        })
        .map(|def| def.name.clone())
}
