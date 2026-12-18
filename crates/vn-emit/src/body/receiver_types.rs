use super::context::FnEmitter;
use vn_tir::{BackendTy, ClassInfo};

impl<'a> FnEmitter<'a> {
    pub(super) fn class_of(&self, ty: BackendTy) -> Option<&'a ClassInfo> {
        match ty.non_nullable(self.tt) {
            BackendTy::Class(c, _) => self.m.classes.get(c.0 as usize),
            BackendTy::Unique(..)
            | BackendTy::Literal(_)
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
            | BackendTy::Task(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Enum(..)
            | BackendTy::Record(_)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => None,
        }
    }

    pub(super) fn core_class_ref(&self, obj: &vn_tir::TirExpr) -> Option<&'static str> {
        if !matches!(obj.kind, vn_tir::TirExprKind::Var) {
            return None;
        }
        let vn_tir::Resolution::NativeGlobal(index) = obj.res else {
            return None;
        };
        let global = vn_core::abi::NATIVE_GLOBALS.get(index as usize)?;
        match global.value {
            vn_core::abi::NativeValue::Class => Some(global.name),
            vn_core::abi::NativeValue::Function | vn_core::abi::NativeValue::Float => None,
        }
    }

    pub(super) fn core_static_op(
        &self,
        obj: &vn_tir::TirExpr,
        name: &std::sync::Arc<str>,
        kind: crate::module_globals::CoreStaticKind,
    ) -> Option<u64> {
        let cls = self.core_class_ref(obj)?;
        let entry = self
            .m
            .core_static_ops
            .get(&(std::sync::Arc::from(cls), std::sync::Arc::clone(name)))?;
        (entry.kind == kind).then_some(entry.op)
    }

    pub(super) fn static_type_name(&self, ty: BackendTy) -> Option<String> {
        use vn_core::RuntimeKind as K;
        let kind = match ty {
            BackendTy::Unique(..) | BackendTy::Literal(_) => {
                return self.static_type_name(ty.representation())
            }
            BackendTy::Num(vn_core::NumKind::Int(_)) => K::Int,
            BackendTy::Num(vn_core::NumKind::Float(_)) => K::Float,
            BackendTy::Bool => K::Bool,
            BackendTy::Char => K::Char,
            BackendTy::Str => K::Str,
            BackendTy::Bytes => K::Bytes,
            BackendTy::Decimal => K::Decimal,
            BackendTy::BigInt => K::BigInt,
            BackendTy::Array(_) => K::Array,
            BackendTy::Map(..) => K::Map,
            BackendTy::Set(_) => K::Set,
            BackendTy::Range(_) => K::Range,
            BackendTy::Task(_) => K::Task,
            BackendTy::Generator(_) => K::Generator,
            BackendTy::AsyncGenerator(_) => K::AsyncGenerator,
            BackendTy::TaskHandle(_) => K::TaskHandle,
            BackendTy::Tuple(_) => K::Tuple,
            BackendTy::Fn(_) => K::Function,
            BackendTy::Enum(id, _) => {
                return self
                    .m
                    .enums
                    .get(id.0 as usize)
                    .map(|info| info.name.to_string());
            }
            BackendTy::Record(_) => {
                return Some(vn_core::intrinsics::PLAIN_OBJECT_TYPE_NAME.to_owned());
            }
            BackendTy::Class(..)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::ClassObject(_)
            | BackendTy::Dynamic(_) => return None,
        };
        Some(kind.name().to_owned())
    }

    pub(super) fn class_ref_of(&self, obj: &vn_tir::TirExpr) -> Option<&'a ClassInfo> {
        let BackendTy::ClassObject(instance) = obj.ty.non_nullable(self.tt) else {
            return None;
        };
        let ci = self.class_of(self.tt.get(instance))?;
        Self::is_class_ref(obj, &ci.name, self.m.globals).then_some(ci)
    }

    pub(super) fn enum_object_of(
        &self,
        obj: &vn_tir::TirExpr,
    ) -> Option<(vn_tir::EnumId, &'a vn_tir::EnumInfo)> {
        if !matches!(obj.kind, vn_tir::TirExprKind::Var) {
            return None;
        }
        let vn_tir::Resolution::GlobalSlot(slot) = obj.res else {
            return None;
        };
        let id = *self.m.enum_objects.get(&slot)?;
        Some((id, self.m.enums.get(id.0 as usize)?))
    }

    pub(super) fn enum_ref_of(&self, obj: &vn_tir::TirExpr) -> Option<&'a vn_tir::EnumInfo> {
        self.enum_object_of(obj).map(|(_, info)| info)
    }

    pub(super) fn core_class_name(&self, ty: BackendTy) -> Option<&'static str> {
        use vn_core::RuntimeKind as T;
        let tag = match ty.non_nullable(self.tt) {
            literal @ BackendTy::Unique(..) | literal @ BackendTy::Literal(_) => {
                return self.core_class_name(literal.representation())
            }
            BackendTy::Array(_) => T::Array,
            BackendTy::Str => T::Str,
            BackendTy::Map(..) => T::Map,
            BackendTy::Set(_) => T::Set,
            BackendTy::Num(kind) => return Some(kind.name()),
            BackendTy::Bool => T::Bool,
            BackendTy::Char => T::Char,
            BackendTy::Bytes => T::Bytes,
            BackendTy::Decimal => T::Decimal,
            BackendTy::BigInt => T::BigInt,
            BackendTy::Generator(_) => T::Generator,
            BackendTy::AsyncGenerator(_) => T::AsyncGenerator,
            BackendTy::Range(_) => T::Range,
            BackendTy::Task(_) => T::Task,
            BackendTy::TaskHandle(_) => T::TaskHandle,
            BackendTy::Tuple(_)
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Enum(..)
            | BackendTy::Fn(_)
            | BackendTy::ClassObject(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => return None,
        };
        vn_core::op_id::core_class_name(tag)
    }
}
