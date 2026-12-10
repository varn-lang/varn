use super::{BackendTy, DynReason, TyTable};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ParamId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ParamOwner {
    Type(Arc<str>),
    Function(Arc<str>),
    Member { of: Arc<str>, name: Arc<str> },
    Closure(u32),
    Extension(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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

    pub fn close_params(&mut self) {
        self.open_params.pop();
    }

    pub fn param_in_scope(&mut self, name: &str) -> Option<BackendTy> {
        let found = self.open_params.iter().rev().find_map(|scope| {
            let at = scope.names.iter().position(|n| n.as_ref() == name)?;
            Some(TypeParamInfo {
                owner: scope.owner.clone(),
                index: at as u16,
                name: scope.names[at].clone(),
            })
        })?;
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

    pub fn param(&self, id: ParamId) -> Option<&TypeParamInfo> {
        self.params.get(id.0 as usize)
    }
}
