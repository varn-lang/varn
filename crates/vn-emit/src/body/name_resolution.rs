use super::context::FnEmitter;
use std::sync::Arc;
use vn_tir::{BackendTy, DynReason, LocalId, Resolution};

impl<'a> FnEmitter<'a> {
    pub(super) fn scopes_outward(&self) -> Vec<&str> {
        let Some(path) = self.namespace.as_deref() else {
            return Vec::new();
        };
        let mut out = vec![path];
        let mut rest = path;
        while let Some((outer, _)) = rest.rsplit_once("::") {
            out.push(outer);
            rest = outer;
        }
        out
    }

    pub(super) fn scoped_global(&self, name: &str) -> Option<u32> {
        self.scopes_outward().into_iter().find_map(|scope| {
            let key = crate::namespaces::scoped_name(Some(scope), name);
            if self.not_yet_bound.contains(&key) {
                return None;
            }
            self.m.globals.get(&key).copied()
        })
    }

    pub(super) fn known_fn(&self, name: vn_core::Atom) -> Option<(u32, u32)> {
        let bare = self.m.interner.resolve(name);
        let scoped = self.scopes_outward().into_iter().find_map(|scope| {
            let key = crate::namespaces::scoped_name(Some(scope), bare);
            self.m.scoped_fns.get(&key).copied()
        });
        scoped.or_else(|| self.m.fns.get(&name).copied())
    }

    pub(super) fn by_name(&self, name: Arc<str>, receiver: BackendTy) -> Resolution {
        if let BackendTy::Dynamic(DynReason::Interface(shape)) = receiver.non_nullable(self.tt)
            && self
                .tt
                .get_shape(shape)
                .iter()
                .any(|field| field.name == name)
        {
            return Resolution::InterfaceMember(vn_core::layout::selector(&name));
        }
        if let BackendTy::Dynamic(DynReason::Param(param)) = receiver.non_nullable(self.tt)
            && let Some(bound) = self.tt.param_bound(param)
            && !matches!(bound, BackendTy::Dynamic(DynReason::Param(_)))
            && let Some(common) = self.bound_member(bound, &name)
        {
            return common;
        }
        if let BackendTy::Dynamic(DynReason::Union(union)) = receiver.non_nullable(self.tt)
            && let Some(common) = self.union_common_member(union, &name)
        {
            return common;
        }
        Resolution::ByName {
            name,
            why: self.by_name_reason(receiver),
        }
    }

    fn bound_member(&self, bound: BackendTy, name: &Arc<str>) -> Option<Resolution> {
        match bound.non_nullable(self.tt) {
            BackendTy::Dynamic(DynReason::Interface(shape)) => self
                .tt
                .get_shape(shape)
                .iter()
                .any(|field| field.name == *name)
                .then(|| Resolution::InterfaceMember(vn_core::layout::selector(name))),
            BackendTy::Class(..) => {
                let ci = self.class_of(bound.non_nullable(self.tt))?;
                match ci.field(name) {
                    Some(field) => Some(Resolution::FieldSlot(field.slot)),
                    None => ci.method_slot(name).map(Resolution::VtableSlot),
                }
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
            | BackendTy::Array(_)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::ClassObject(_)
            | BackendTy::Generator(_)
            | BackendTy::AsyncGenerator(_)
            | BackendTy::Task(_)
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

    fn union_common_member(&self, union: vn_tir::UnionId, name: &str) -> Option<Resolution> {
        let mut common: Option<Resolution> = None;
        let mut agree = true;
        for member in self.tt.get_union(union) {
            let member = member.non_nullable(self.tt);
            let res = match member {
                BackendTy::Record(_) => Resolution::RecordSlot(self.record_slot(member, name)?),
                BackendTy::Class(..) => {
                    let ci = self.class_of(member)?;
                    match ci.field(name) {
                        Some(field) => Resolution::FieldSlot(field.slot),
                        None => Resolution::VtableSlot(ci.method_slot(name)?),
                    }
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
                | BackendTy::Array(_)
                | BackendTy::Map(..)
                | BackendTy::Set(_)
                | BackendTy::Range(_)
                | BackendTy::ClassObject(_)
                | BackendTy::Generator(_)
                | BackendTy::AsyncGenerator(_)
                | BackendTy::Task(_)
                | BackendTy::TaskHandle(_)
                | BackendTy::Tuple(_)
                | BackendTy::Enum(..)
                | BackendTy::Fn(_)
                | BackendTy::Nullable(_)
                | BackendTy::Void
                | BackendTy::Never
                | BackendTy::Dynamic(_) => return None,
            };
            match &common {
                None => common = Some(res),
                Some(known) if *known == res => {}
                Some(_) => agree = false,
            }
        }
        if agree {
            common
        } else {
            Some(Resolution::InterfaceMember(vn_core::layout::selector(name)))
        }
    }

    pub(super) fn by_name_reason(&self, receiver: BackendTy) -> DynReason {
        match receiver.non_nullable(self.tt) {
            BackendTy::Dynamic(reason) => reason,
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
            | BackendTy::Never => DynReason::CoreMember,
            BackendTy::Class(..) => {
                unreachable!("every member of a class has a field or vtable slot")
            }
        }
    }

    pub(super) fn resolve_name(&mut self, name: &str) -> Resolution {
        for scope in self.scopes.iter().rev() {
            if let Some(id) = scope.get(name) {
                return Resolution::Local(*id);
            }
        }
        if let Some(i) = self.params.iter().position(|p| p.as_ref() == name) {
            return Resolution::Param(i as u32);
        }
        if let Some((at, param)) = self.type_scope
            && name == vn_core::type_args_scope_binding(at)
        {
            return Resolution::Param(param);
        }
        if self.outer_names.contains(name) {
            let idx = match self.captures.iter().position(|c| c.as_ref() == name) {
                Some(i) => i,
                None => {
                    self.captures.push(Arc::from(name));
                    self.captures.len() - 1
                }
            };
            return Resolution::Upvalue(idx as u32);
        }
        if let Some(slot) = self.scoped_global(name) {
            return Resolution::GlobalSlot(slot);
        }
        if let Some(&slot) = self.m.globals.get(name) {
            return Resolution::GlobalSlot(slot);
        }
        if let Some(idx) = vn_core::abi::native_global_index(name) {
            return Resolution::NativeGlobal(idx);
        }
        Resolution::ByName {
            name: Arc::from(name),
            why: DynReason::Declared,
        }
    }

    pub(crate) fn declared_ty(&mut self, offset: u32) -> Option<BackendTy> {
        let resolved = self.m.declared_types.get(&offset)?;
        Some(crate::ty::lower_type(
            resolved,
            self.m.checker_table,
            self.m.interner,
            self.tt,
            self.m.names,
        ))
    }

    pub(super) fn bind_local(&mut self, name: Arc<str>, ty: BackendTy) -> LocalId {
        let id = LocalId(self.locals.len() as u32);
        self.locals.push(ty);
        self.bindings.push(vn_tir::TirBinding {
            name: name.clone(),
            slot: vn_tir::TirSlot::Local(id.0),
            visible: vn_tir::Span {
                start: self.cursor,
                end: u32::MAX,
            },
        });
        self.scopes.last_mut().unwrap().insert(name, id);
        id
    }
}
