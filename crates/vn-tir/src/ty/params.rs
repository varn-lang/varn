use super::{BackendTy, DynReason, TyTable};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ParamId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ParamOwner {
    Type(Arc<str>),
    Function(Arc<str>),
    Member { of: Arc<str>, name: Arc<str> },
    Closure(u32),
    Extension(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct TypeParamInfo {
    pub owner: ParamOwner,
    pub index: u16,
    pub name: Arc<str>,
}

#[derive(Debug, Clone)]
pub(super) struct OpenParams {
    owner: ParamOwner,
    names: Vec<Arc<str>>,
}

impl TyTable {
    pub fn open_params(&mut self, owner: ParamOwner, names: Vec<Arc<str>>) {
        self.open_params.push(OpenParams { owner, names });
    }

    pub fn open_owner(&self, at: usize) -> Option<&ParamOwner> {
        self.open_params.get(at).map(|scope| &scope.owner)
    }

    pub fn open_depth(&self) -> usize {
        self.open_params.len()
    }

    pub fn take_outermost_touched(&mut self) -> Option<usize> {
        self.outermost_touched.take()
    }

    pub fn restore_outermost_touched(&mut self, at: Option<usize>) {
        self.outermost_touched = match (self.outermost_touched, at) {
            (Some(held), Some(restored)) => Some(held.min(restored)),
            (held, restored) => held.or(restored),
        };
    }

    pub fn close_params(&mut self) {
        self.open_params.pop();
    }

    pub fn bound_open_param(&mut self, index: usize, bound: BackendTy) {
        let Some(scope) = self.open_params.last() else {
            return;
        };
        let Some(name) = scope.names.get(index).cloned() else {
            return;
        };
        let info = TypeParamInfo {
            owner: scope.owner.clone(),
            index: index as u16,
            name,
        };
        let id = self.intern_param(info);
        self.param_bounds.insert(id.0, bound);
    }

    pub fn param_bound(&self, id: ParamId) -> Option<BackendTy> {
        self.param_bounds.get(&id.0).copied()
    }

    pub fn param_in_scope(&mut self, name: &str) -> Option<BackendTy> {
        let (scope_at, found) =
            self.open_params
                .iter()
                .enumerate()
                .rev()
                .find_map(|(scope_at, scope)| {
                    let at = scope.names.iter().position(|n| n.as_ref() == name)?;
                    Some((
                        scope_at,
                        TypeParamInfo {
                            owner: scope.owner.clone(),
                            index: at as u16,
                            name: scope.names[at].clone(),
                        },
                    ))
                })?;
        if !matches!(found.owner, ParamOwner::Type(_)) {
            self.outermost_touched = Some(
                self.outermost_touched
                    .map_or(scope_at, |held| held.min(scope_at)),
            );
        }
        Some(BackendTy::Dynamic(DynReason::Param(
            self.intern_param(found),
        )))
    }

    pub fn intern_param(&mut self, info: TypeParamInfo) -> ParamId {
        if let Some(at) = self.params.iter().position(|known| *known == info) {
            return ParamId(at as u32);
        }
        self.params.push(info);
        ParamId(self.params.len() as u32 - 1)
    }

    pub fn mentions_param(&self, ty: BackendTy) -> bool {
        let at = |id| self.contains(id) && self.mentions_param(self.get(id));
        match ty {
            BackendTy::Dynamic(DynReason::Param(_)) => true,
            BackendTy::Array(inner) | BackendTy::Set(inner) | BackendTy::Nullable(inner) => {
                at(inner)
            }
            BackendTy::Map(key, value) => at(key) || at(value),
            BackendTy::Tuple(list) => {
                self.contains_list(list)
                    && self.get_list(list).iter().any(|t| self.mentions_param(*t))
            }
            BackendTy::Dynamic(
                DynReason::HostBoundary
                | DynReason::Union(_)
                | DynReason::IndexSignature
                | DynReason::Declared
                | DynReason::Opaque
                | DynReason::CoreMember
                | DynReason::Spread
                | DynReason::Interface(_)
                | DynReason::Generic
                | DynReason::Boxed
                | DynReason::Runtime,
            )
            | BackendTy::Unique(..)
            | BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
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
            | BackendTy::Void
            | BackendTy::Never => false,
        }
    }

    pub fn param(&self, id: ParamId) -> Option<&TypeParamInfo> {
        self.params.get(id.0 as usize)
    }
}
