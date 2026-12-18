use super::context::{Builder, Result};
use crate::from_tir::describe::Describer;
use crate::ssa::ir::Value;
use std::sync::Arc;
use vn_core::runtime_ops::RuntimeOp;
use vn_core::type_desc::{Binding, FUNCTION_BINDING};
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
            | BackendTy::Enum(..)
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
        | TirExprKind::MakeVariant { .. }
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
        | TirExprKind::VariantName { .. }
        | TirExprKind::VariantPayload { .. }
        | TirExprKind::TypeTest { .. }
        | TirExprKind::ShapeTest { .. }
        | TirExprKind::DynamicTypeTest { .. }
        | TirExprKind::Closure { .. }
        | TirExprKind::Select { .. }
        | TirExprKind::Seq { .. }
        | TirExprKind::Length { .. }
        | TirExprKind::SuperCall { .. }
        | TirExprKind::SuperField { .. }
        | TirExprKind::RangeLit { .. }
        | TirExprKind::TypeArgs(_)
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
        if let TirExprKind::MakeVariant { .. } = &e.kind
            && let BackendTy::Enum(_, args) = e.ty.non_nullable(&self.tir.types)
            && args != vn_tir::TyListId::NONE
        {
            return self.stamp_enum(e.ty, value);
        }
        if let TirExprKind::Call { .. } = &e.kind
            && let BackendTy::Class(class, args) = e.ty.non_nullable(&self.tir.types)
            && args != vn_tir::TyListId::NONE
            && self
                .tir
                .class_origins
                .get(class.0 as usize)
                .is_some_and(Option::is_some)
        {
            let type_args = self.tir.types.get_list(args).to_vec();
            self.seal_native_result(value, class, &type_args)?;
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
            BackendTy::Unique(..)
            | BackendTy::Literal(_)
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
            | BackendTy::Class(..)
            | BackendTy::Tuple(_)
            | BackendTy::Enum(..)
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
        let mut describer = self.describer();
        let desc = describer.describe(ty)?;
        let born = if let TypeDesc::Nullable(inner) = &desc {
            inner
        } else {
            &desc
        };
        if is_constant(&describer, born) && !born.holds_collections() {
            let token = self.constant_type(born);
            return Ok(self.stamp(value, token));
        }
        let (op, sources) = match self.type_sources(&describer)? {
            Some(sources) => (RuntimeOp::ReifyIn, sources.to_vec()),
            None => (RuntimeOp::Reify, Vec::new()),
        };
        Ok(self.call_typed_op(
            value,
            &[],
            &desc,
            &describer.witnesses,
            &sources,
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
        let mut describer = self.describer();
        let desc = describer.describe(node_ty)?;
        if describer.unreified_own {
            return Err(crate::OptError::Unsupported(
                "a function that a decorator or `@parallel` replaces cannot test or cast against its own type parameter: the call's type arguments do not reach it",
            ));
        }
        let Some(sources) = self.type_sources(&describer)? else {
            return Ok(self.call_typed_op(v, &[], &desc, &describer.witnesses, &[], ty, op_id));
        };
        let closing = if op_id == RuntimeOp::Conform.id() || op_id == RuntimeOp::Decode.id() {
            RuntimeOp::DecodeIn.id()
        } else if op_id == RuntimeOp::Fits.id() {
            RuntimeOp::FitsIn.id()
        } else {
            return Err(crate::OptError::Unsupported(
                "only casts and tests can check against a type parameter",
            ));
        };
        Ok(self.call_typed_op(v, &[], &desc, &describer.witnesses, &sources, ty, closing))
    }

    pub(super) fn lower_native_decode(
        &mut self,
        args: &[Value],
        node_ty: BackendTy,
        ty: BackendTy,
        op_id: u64,
    ) -> Result<Value> {
        let mut describer = self.describer();
        let desc = describer.describe(node_ty)?;
        let sources = match self.type_sources(&describer)? {
            Some(sources) => sources,
            None => [self.null_value(), self.null_value()],
        };
        let (first, rest) = args.split_first().ok_or(crate::OptError::Unsupported(
            "a typed decoder reads at least one argument",
        ))?;
        Ok(self.call_typed_op(
            *first,
            rest,
            &desc,
            &describer.witnesses,
            &sources,
            ty,
            op_id,
        ))
    }

    pub(super) fn lower_type_args(&mut self, type_args: &[BackendTy]) -> Result<Value> {
        let mut describer = self.describer();
        let args: Vec<TypeDesc> = type_args
            .iter()
            .map(|arg| describer.describe(*arg))
            .collect::<Result<_>>()?;
        let desc = TypeDesc::Instance(vec![Binding {
            owner: FUNCTION_BINDING,
            args,
        }]);
        self.type_token(&describer, desc)
    }

    fn type_token(&mut self, describer: &Describer<'_>, desc: TypeDesc) -> Result<Value> {
        if is_constant(describer, &desc) {
            return Ok(self.constant_type(&desc));
        }
        if !depends_on_the_run(describer) {
            return Ok(self.null_value());
        }
        let [receiver, token] = match self.type_sources(describer)? {
            Some(sources) => sources,
            None => [self.null_value(), self.null_value()],
        };
        Ok(self.call_typed_op(
            receiver,
            &[],
            &desc,
            &describer.witnesses,
            &[token],
            BackendTy::Dynamic(DynReason::Boxed),
            RuntimeOp::TypeArgs.id(),
        ))
    }

    fn constant_type(&mut self, desc: &TypeDesc) -> Value {
        self.emit(
            SsaOp::ConstType(Arc::from(desc.encode())),
            BackendTy::Dynamic(DynReason::Boxed),
        )
    }

    fn stamp_enum(&mut self, ty: BackendTy, value: Value) -> Result<Value> {
        let BackendTy::Enum(_, args) = ty.non_nullable(&self.tir.types) else {
            return Ok(value);
        };
        let mut describer = self.describer();
        let described = describer.arguments(args)?;
        let desc = TypeDesc::Instance(vec![Binding {
            owner: 0,
            args: described,
        }]);
        let token = self.type_token(&describer, desc)?;
        let stamped = self.emit(
            SsaOp::CallNativeOp {
                object: value,
                args: vec![token],
                op_id: RuntimeOp::Stamp.id(),
            },
            BackendTy::Dynamic(DynReason::Boxed),
        );
        Ok(self.emit(SsaOp::Cast { operand: stamped }, ty))
    }

    pub(super) fn remember_type(&mut self, value: Value, ty: BackendTy) -> Result<Value> {
        let mut describer = self.describer();
        let desc = describer.describe(ty)?;
        if is_constant(&describer, &desc) {
            let token = self.constant_type(&desc);
            return Ok(self.emit(
                SsaOp::CallNativeOp {
                    object: value,
                    args: vec![token],
                    op_id: RuntimeOp::Stamp.id(),
                },
                BackendTy::Dynamic(DynReason::Boxed),
            ));
        }
        let held = self.value_ty(value);
        let (op, sources) = match self.type_sources(&describer)? {
            Some(sources) => (RuntimeOp::ReifyIn, sources.to_vec()),
            None => (RuntimeOp::Reify, Vec::new()),
        };
        Ok(self.call_typed_op(
            value,
            &[],
            &desc,
            &describer.witnesses,
            &sources,
            held,
            op.id(),
        ))
    }

    fn stamp(&mut self, value: Value, token: Value) -> Value {
        let held = self.value_ty(value);
        let stamped = self.emit(
            SsaOp::CallNativeOp {
                object: value,
                args: vec![token],
                op_id: RuntimeOp::Stamp.id(),
            },
            BackendTy::Dynamic(DynReason::Boxed),
        );
        self.emit(SsaOp::Cast { operand: stamped }, held)
    }

    pub(super) fn running_function(&self) -> Option<&'m vn_tir::TirFunction> {
        let id = match self.inlining.last() {
            Some(frame) => Some(frame.func),
            None => self.self_fn,
        };
        self.tir.function(id?)
    }

    fn describer(&self) -> Describer<'m> {
        let mut describer = Describer::within(self.tir, self.receiver_class());
        describer.function = self
            .running_function()
            .filter(|function| function.type_args_param.is_some())
            .map(|function| Arc::from(vn_tir::package::declared_name(&function.name)));
        if let Some(function) = self
            .running_function()
            .filter(|function| !function.type_scopes.is_empty())
        {
            describer.scopes = function.type_scopes.clone();
        }
        describer.untokened = self
            .running_function()
            .filter(|function| {
                function.type_args_param.is_none() && function.type_scopes.is_empty()
            })
            .map(|function| Arc::from(vn_tir::package::declared_name(&function.name)));
        describer
    }

    fn type_sources(&mut self, describer: &Describer<'_>) -> Result<Option<[Value; 2]>> {
        if !describer.uses_receiver && !describer.uses_type_args {
            return Ok(None);
        }
        let receiver = if describer.uses_receiver {
            self.this_value()
        } else {
            self.null_value()
        };
        let chain: Vec<vn_tir::Resolution> = match self.running_function() {
            Some(function) if describer.uses_type_args => function
                .type_args_param
                .map(vn_tir::Resolution::Param)
                .into_iter()
                .chain(
                    function
                        .type_captures
                        .iter()
                        .copied()
                        .map(vn_tir::Resolution::Upvalue),
                )
                .collect(),
            Some(_) | None => Vec::new(),
        };
        let mut token = None;
        for res in chain.into_iter().rev() {
            let own = self.lower_expr(&vn_tir::TirExpr {
                kind: TirExprKind::Var,
                ty: BackendTy::Dynamic(DynReason::Boxed),
                res,
                span: vn_tir::Span::EMPTY,
            })?;
            token = Some(match token {
                None => own,
                Some(outer) => self.emit(
                    SsaOp::CallNativeOp {
                        object: outer,
                        args: vec![own],
                        op_id: vn_core::runtime_ops::RuntimeOp::MergeTypeArgs.id(),
                    },
                    BackendTy::Dynamic(DynReason::Boxed),
                ),
            });
        }
        let token = match token {
            Some(token) => token,
            None => self.null_value(),
        };
        Ok(Some([receiver, token]))
    }

    fn null_value(&mut self) -> Value {
        self.emit(SsaOp::ConstNull, BackendTy::Dynamic(DynReason::Boxed))
    }

    fn call_typed_op(
        &mut self,
        v: Value,
        ahead: &[Value],
        desc: &TypeDesc,
        witnesses: &[Arc<str>],
        leading: &[Value],
        ty: BackendTy,
        op_id: u64,
    ) -> Value {
        let text = self.emit(SsaOp::ConstStr(Arc::from(desc.encode())), BackendTy::Str);
        let mut args = ahead.to_vec();
        args.push(text);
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
        class: ClassId,
        type_args: &[BackendTy],
    ) -> Result<()> {
        let mut describer = self.describer();
        let described: Vec<TypeDesc> = type_args
            .iter()
            .map(|arg| describer.describe(*arg))
            .collect::<Result<_>>()?;
        self.seal(instance, class, described, &mut describer)
    }

    pub(super) fn seal_native_result(
        &mut self,
        instance: Value,
        class: ClassId,
        type_args: &[BackendTy],
    ) -> Result<()> {
        let mut describer = self.describer();
        let described: Vec<TypeDesc> = type_args
            .iter()
            .map(|arg| describer.describe(*arg))
            .collect::<Result<_>>()?;
        let Some(info) = self.tir.class(class) else {
            return Ok(());
        };
        let held: Vec<(u16, BackendTy)> = info
            .fields
            .iter()
            .filter(|field| info.is_public_field(&field.name))
            .map(|field| (field.slot, field.ty))
            .collect();
        let name = info.name.clone();
        self.seal(instance, class, described.clone(), &mut describer)?;
        for (slot, ty) in held {
            let BackendTy::Class(inner, inner_args) = ty.non_nullable(&self.tir.types) else {
                continue;
            };
            if inner_args == vn_tir::TyListId::NONE {
                continue;
            }
            describer
                .substitutions
                .push((name.clone(), described.clone()));
            let inner_described = describer.arguments(inner_args);
            describer.substitutions.pop();
            let loaded = self.emit(
                SsaOp::GetFixedField {
                    object: instance,
                    slot,
                    offset: 0,
                    access: vn_core::FieldAccess::Slot,
                },
                BackendTy::Dynamic(DynReason::Boxed),
            );
            self.seal(loaded, inner, inner_described?, &mut describer)?;
        }
        Ok(())
    }

    fn seal(
        &mut self,
        instance: Value,
        class: ClassId,
        first: Vec<TypeDesc>,
        describer: &mut Describer<'m>,
    ) -> Result<()> {
        let outer = describer.substitutions.len();
        let mut bindings = Vec::new();
        let mut current = Some(class);
        let mut described = first;
        let mut visited = 0;
        while let Some(id) = current
            && visited <= self.tir.classes.len()
            && let Some(info) = self.tir.class(id)
        {
            if !described.is_empty() {
                bindings.push(Binding {
                    owner: describer.level_of(&info.name),
                    args: described.clone(),
                });
                describer
                    .substitutions
                    .push((info.name.clone(), described.clone()));
            }
            described = info
                .parent_args
                .iter()
                .map(|arg| describer.describe(*arg))
                .collect::<Result<_>>()?;
            current = info.parent;
            visited += 1;
        }
        describer.substitutions.truncate(outer);
        if bindings.is_empty() {
            return Ok(());
        }
        let token = self.type_token(describer, TypeDesc::Instance(bindings))?;
        self.stamp(instance, token);
        Ok(())
    }
}

fn depends_on_the_run(describer: &Describer<'_>) -> bool {
    !describer.witnesses.is_empty() || describer.uses_receiver || describer.uses_type_args
}

fn is_constant(describer: &Describer<'_>, desc: &TypeDesc) -> bool {
    !depends_on_the_run(describer) && desc.is_closed()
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
