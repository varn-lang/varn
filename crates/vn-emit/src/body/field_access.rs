use super::context::FnEmitter;
use std::sync::Arc;
use vn_tir::{BackendTy, Resolution, Span, TirExpr, TirExprKind};

impl<'a> FnEmitter<'a> {
    pub(super) fn field_access(
        &mut self,
        obj: TirExpr,
        name: Arc<str>,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        self.member_access(obj, name, ty, span, true)
    }

    pub(super) fn field_place(
        &mut self,
        obj: TirExpr,
        name: Arc<str>,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        self.member_access(obj, name, ty, span, false)
    }

    pub(super) fn static_field(
        &mut self,
        obj: TirExpr,
        name: Arc<str>,
        ty: BackendTy,
        span: Span,
        slot: u16,
    ) -> TirExpr {
        let declared = self
            .class_ref_of(&obj)
            .or_else(|| {
                if let BackendTy::ClassObject(instance) = obj.ty.non_nullable(self.tt) {
                    self.class_of(self.tt.get(instance))
                } else {
                    None
                }
            })
            .and_then(|ci| ci.static_at(slot))
            .map(|s| s.ty)
            .unwrap_or(ty);
        let ty = if ty != declared && ty == declared.non_nullable(self.tt) {
            ty
        } else {
            declared
        };
        TirExpr {
            kind: TirExprKind::Field {
                object: Box::new(obj),
                name,
            },
            ty,
            res: Resolution::StaticField(slot),
            span,
        }
    }

    pub(super) fn record_slot(&self, receiver: BackendTy, name: &str) -> Option<u16> {
        let BackendTy::Record(shape) = receiver.non_nullable(self.tt) else {
            return None;
        };
        let fields = self.tt.get_shape(shape);
        if !fields.iter().any(|field| field.name.as_ref() == name) {
            return None;
        }
        let slot = vn_core::record_layout::record_slot(
            name,
            fields.iter().map(|field| field.name.as_ref()),
        );
        u16::try_from(slot).ok()
    }

    pub(super) fn member_access(
        &mut self,
        obj: TirExpr,
        name: Arc<str>,
        ty: BackendTy,
        span: Span,
        read: bool,
    ) -> TirExpr {
        let recv_ty = obj.ty;
        if read && let BackendTy::Enum(id) = obj.ty.non_nullable(self.tt) {
            let getter = vn_core::AccessorKind::Get.key(&name);
            let slot = self
                .m
                .enums
                .get(id.0 as usize)
                .and_then(|info| info.member_slot(&getter));
            if let Some(slot) = slot {
                return TirExpr {
                    kind: TirExprKind::MethodCall {
                        recv: Box::new(obj),
                        name: Arc::from(getter),
                        args: Vec::new(),
                    },
                    ty,
                    res: Resolution::VtableSlot(slot),
                    span,
                };
            }
        }
        if read && matches!(obj.ty.non_nullable(self.tt), BackendTy::Enum(_)) {
            if name.as_ref() == vn_core::MemberKey::RawValue.name() {
                return TirExpr {
                    kind: TirExprKind::Discriminant {
                        value: Box::new(obj),
                    },
                    ty: BackendTy::INT,
                    res: Resolution::None,
                    span,
                };
            }
            if name.as_ref() == vn_core::MemberKey::Name.name()
                || name.as_ref() == vn_core::MemberKey::VariantName.name()
            {
                return TirExpr {
                    kind: TirExprKind::VariantName {
                        value: Box::new(obj),
                    },
                    ty: BackendTy::Str,
                    res: Resolution::None,
                    span,
                };
            }
        }
        if read
            && name.as_ref() == vn_core::MemberKey::Length.name()
            && matches!(
                obj.ty.non_nullable(self.tt),
                BackendTy::Array(_) | BackendTy::Tuple(_) | BackendTy::Str | BackendTy::Bytes
            )
        {
            return TirExpr {
                kind: TirExprKind::Length {
                    operand: Box::new(obj),
                },
                ty: BackendTy::INT,
                res: Resolution::None,
                span,
            };
        }
        if read
            && obj.ty == obj.ty.non_nullable(self.tt)
            && let Some(cls) = self.core_class_name(obj.ty)
            && let Some(&op_id) = self.m.core_ops.get(&(
                Arc::from(cls),
                Arc::from(vn_core::AccessorKind::Get.key(&name)),
            ))
        {
            return TirExpr {
                kind: TirExprKind::MethodCall {
                    recv: Box::new(obj),
                    name,
                    args: Vec::new(),
                },
                ty,
                res: Resolution::NativeOp(op_id),
                span,
            };
        }
        if read
            && matches!(ty, BackendTy::Fn(_))
            && obj.ty == obj.ty.non_nullable(self.tt)
            && let Some(cls) = self.core_class_name(obj.ty)
            && let Some(&op_id) = self.m.core_ops.get(&(Arc::from(cls), name.clone()))
            && let Some(bound) = self.bind_core_method(obj.clone(), name.clone(), op_id, ty, span)
        {
            return bound;
        }
        if let BackendTy::Enum(id) = obj.ty.non_nullable(self.tt)
            && let Some(info) = self.m.enums.get(id.0 as usize)
            && Self::is_class_ref(
                &obj,
                info.binding.as_ref().unwrap_or(&info.name),
                self.m.globals,
            )
            && let Some(variant) = info.variants.iter().find(|v| v.name == name)
            && info
                .variant_global(&variant.name)
                .is_some_and(|global| self.m.globals.contains_key(&global))
        {
            return TirExpr {
                kind: TirExprKind::Field {
                    object: Box::new(obj),
                    name,
                },
                ty,
                res: Resolution::EnumVariant {
                    enum_id: id,
                    tag: variant.tag,
                },
                span,
            };
        }
        if read
            && let Some(op_id) =
                self.core_static_op(&obj, &name, crate::module_globals::CoreStaticKind::Value)
        {
            return TirExpr {
                kind: TirExprKind::MethodCall {
                    recv: Box::new(TirExpr {
                        kind: TirExprKind::NullLit,
                        ty: BackendTy::Dynamic(vn_tir::DynReason::Boxed),
                        res: Resolution::None,
                        span,
                    }),
                    name,
                    args: Vec::new(),
                },
                ty,
                res: Resolution::NativeOp(op_id),
                span,
            };
        }
        if let Some(ci) = self.class_ref_of(&obj)
            && let Some(slot) = ci.static_slot(&name)
        {
            return self.static_field(obj, name, ty, span, slot);
        }
        if let Some(ei) = self.enum_ref_of(&obj) {
            if let Some(slot) = ei.static_slot(&name) {
                return self.static_field(obj, name, ty, span, slot);
            }
            let getter = vn_core::AccessorKind::Get.key(&name);
            if read
                && let Some(slot) = ei.static_slot(&getter)
                && let Some(callee_ty) = ei.static_at(slot).map(|s| s.ty)
            {
                return self.accessor_call(
                    obj,
                    Arc::from(getter),
                    slot,
                    Vec::new(),
                    ty,
                    Some(callee_ty),
                    span,
                );
            }
        }
        if let BackendTy::ClassObject(instance) = obj.ty.non_nullable(self.tt)
            && let Some(ci) = self.class_of(self.tt.get(instance))
        {
            if let Some(slot) = ci.static_slot(&name) {
                return self.static_field(obj, name, ty, span, slot);
            }
            let getter = vn_core::AccessorKind::Get.key(&name);
            if read
                && let Some(slot) = ci.static_slot(&getter)
                && let Some(callee_ty) = ci.static_at(slot).map(|s| s.ty)
            {
                return self.accessor_call(
                    obj,
                    Arc::from(getter),
                    slot,
                    Vec::new(),
                    ty,
                    Some(callee_ty),
                    span,
                );
            }
        }
        if let Some(ci) = self.class_of(obj.ty) {
            if let Some(field) = ci.field(&name).cloned() {
                let instantiates = read
                    && ty != field.ty
                    && self.tt.mentions_param(field.ty)
                    && !self.tt.mentions_param(ty);
                let checked = ty;
                let keeps_checked = ty == field.ty
                    || ty == field.ty.non_nullable(self.tt)
                    || (matches!(field.ty, BackendTy::Dynamic(_))
                        && !matches!(ty, BackendTy::Dynamic(_)));
                let ty = if keeps_checked { ty } else { field.ty };
                let held = TirExpr {
                    kind: TirExprKind::Field {
                        object: Box::new(obj),
                        name,
                    },
                    ty,
                    res: Resolution::FieldSlot(field.slot),
                    span,
                };
                return if instantiates {
                    self.cast_to(held, checked)
                } else {
                    held
                };
            }
            let getter = vn_core::AccessorKind::Get.key(&name);
            if read && let Some(slot) = ci.method_slot(&getter) {
                return TirExpr {
                    kind: TirExprKind::MethodCall {
                        recv: Box::new(obj),
                        name: Arc::from(getter),
                        args: Vec::new(),
                    },
                    ty,
                    res: Resolution::VtableSlot(slot),
                    span,
                };
            }
        }
        if let BackendTy::Enum(id) = obj.ty.non_nullable(self.tt)
            && let Some(field) = self
                .m
                .enums
                .get(id.0 as usize)
                .and_then(|info| info.field(&name))
        {
            let keeps_checked = ty == field.ty
                || ty == field.ty.non_nullable(self.tt)
                || (matches!(field.ty, BackendTy::Dynamic(_))
                    && !matches!(ty, BackendTy::Dynamic(_)));
            return TirExpr {
                kind: TirExprKind::Field {
                    object: Box::new(obj),
                    name,
                },
                ty: if keeps_checked { ty } else { field.ty },
                res: Resolution::FieldSlot(field.slot),
                span,
            };
        }
        let method = if read && let BackendTy::Class(class) = recv_ty.non_nullable(self.tt) {
            self.m
                .classes
                .get(class.0 as usize)
                .and_then(|info| info.method_slot(&name))
        } else {
            None
        };
        if method.is_none()
            && matches!(obj.kind, TirExprKind::Var)
            && matches!(recv_ty.non_nullable(self.tt), BackendTy::Record(_))
            && self.record_slot(recv_ty, &name).is_none()
        {
            return TirExpr {
                kind: TirExprKind::NullLit,
                ty,
                res: Resolution::None,
                span,
            };
        }
        let res = match (self.record_slot(recv_ty, &name), method) {
            (Some(slot), _) => Resolution::RecordSlot(slot),
            (None, Some(slot)) => Resolution::VtableSlot(slot),
            (None, None) => self.by_name(name.clone(), recv_ty),
        };
        TirExpr {
            kind: TirExprKind::Field {
                object: Box::new(obj),
                name,
            },
            ty,
            res,
            span,
        }
    }
}
