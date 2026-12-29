use super::context::{Builder, Result};
use crate::ssa::ir::Value;
use std::sync::Arc;
use vn_tir::inlinable::CallSite;
use vn_tir::{BackendTy, ClassId, EnumId, FnId, TirArg, TirClassDef, TirExpr};

impl<'m> Builder<'m> {
    pub(super) fn try_inline_method_call(
        &mut self,
        recv: &TirExpr,
        receiver: Value,
        name: &str,
        args: &[TirArg],
        call_ty: BackendTy,
    ) -> Result<Option<Value>> {
        let Some(func) = self.inlinable_method(recv, name, args, CallSite::Called) else {
            return Ok(None);
        };
        self.try_inline_body_call(
            func,
            args,
            CallSite::Called,
            call_ty,
            false,
            Some(receiver),
            None,
        )
    }

    pub(super) fn inlinable_method(
        &self,
        recv: &TirExpr,
        name: &str,
        args: &[TirArg],
        site: CallSite,
    ) -> Option<FnId> {
        if self.mode == crate::from_tir::CompileMode::Debuggable || self.inlining.len() >= 4 {
            return None;
        }
        let func = if let BackendTy::Class(class, _) = recv.ty {
            self.devirtualized_method(class, name)?
        } else {
            self.enum_method(recv.ty.enum_id()?, name)?
        };
        (!self.inlining.iter().any(|frame| frame.func == func)
            && self.method_inlinable(func, args, site))
        .then_some(func)
    }

    fn enum_method(&self, id: EnumId, name: &str) -> Option<FnId> {
        let Some(def) = self.tir.class_defs.iter().find(|d| d.enum_id == Some(id)) else {
            let borrowed = (id, Arc::from(name));
            return self.tir.enum_fast_paths.get(&borrowed).copied();
        };
        let method = def.instance_member(name)?;
        let settled = method.decorators.is_empty()
            && self
                .tir
                .function(method.func)
                .is_some_and(|f| f.type_args_param.is_none());
        settled.then_some(method.func)
    }

    pub(super) fn devirtualized_method(&self, class: ClassId, name: &str) -> Option<FnId> {
        let def = self.class_def(class)?;
        if !def.decorators.is_empty() || self.is_exported_class(def) {
            return None;
        }
        let mut owner = def;
        let method = loop {
            if let Some(member) = owner.instance_member(name) {
                break member;
            }
            owner = self.class_def(owner.parent?)?;
            if !owner.decorators.is_empty() || self.is_exported_class(owner) {
                return None;
            }
        };
        if !method.decorators.is_empty() || self.subclass_overrides(class, name) {
            return None;
        }
        Some(method.func)
    }

    pub(super) fn is_exported_class(&self, def: &TirClassDef) -> bool {
        self.tir.exports.iter().any(|e| e.local == def.name)
    }

    fn subclass_overrides(&self, class: ClassId, name: &str) -> bool {
        self.tir.class_defs.iter().any(|d| {
            d.class_id != Some(class)
                && d.instance_member(name).is_some()
                && self.descends_from(d, class)
        })
    }

    pub(super) fn descends_from(&self, def: &TirClassDef, class: ClassId) -> bool {
        let mut cur = def.parent;
        for _ in 0..=self.tir.class_defs.len() {
            let Some(p) = cur else {
                return false;
            };
            if p == class {
                return true;
            }
            cur = self.class_def(p).and_then(|d| d.parent);
        }
        false
    }
}
