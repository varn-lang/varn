use super::*;

impl<'m> Builder<'m> {
    pub(super) fn type_token(
        &mut self,
        describer: &Describer<'_>,
        desc: TypeDesc,
    ) -> Result<Value> {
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
            &[token],
            BackendTy::Dynamic(DynReason::Boxed),
            RuntimeOp::TypeArgs.id(),
        ))
    }

    pub(super) fn constant_type(&mut self, desc: &TypeDesc) -> Value {
        self.emit(
            SsaOp::ConstType(Arc::from(desc.encode())),
            BackendTy::Dynamic(DynReason::Boxed),
        )
    }

    pub(super) fn stamp_enum(&mut self, ty: BackendTy, value: Value) -> Result<Value> {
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

    pub(in super::super) fn remember_type(&mut self, value: Value, ty: BackendTy) -> Result<Value> {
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
        Ok(self.call_typed_op(value, &[], &desc, &sources, held, op.id()))
    }

    pub(super) fn stamp(&mut self, value: Value, token: Value) -> Value {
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

    pub(in super::super) fn instantiate(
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

    pub(in super::super) fn seal_native_result(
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

    pub(super) fn seal(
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
