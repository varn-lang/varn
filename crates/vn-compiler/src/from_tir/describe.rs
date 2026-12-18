use crate::OptError;
type Result<T> = std::result::Result<T, OptError>;
use std::sync::Arc;
use vn_core::type_desc::{Binding, FieldDesc};
use vn_core::{ClassRef, RuntimeKind, TypeDesc};
use vn_tir::{
    BackendTy, DynReason, ParamId, ParamOwner, ShapeId, TirFunction, TirModule, TyId, UnionId,
};
use vn_types::chunk::ParamContract;
mod contract;
mod lowering;
pub(crate) use contract::*;

pub(crate) struct Describer<'m> {
    tir: &'m TirModule,
    open: Vec<OpenScope>,
    receiver_class: Option<Arc<str>>,
    pub substitutions: Vec<(Arc<str>, Vec<TypeDesc>)>,
    pub uses_receiver: bool,
    pub function: Option<Arc<str>>,
    pub uses_type_args: bool,
    pub scopes: Vec<ParamOwner>,
    pub untokened: Option<Arc<str>>,
    pub unreified_own: bool,
}

#[derive(Clone, PartialEq)]
enum OpenScope {
    Shape(ShapeId),
    Union(UnionId),
    Class(vn_tir::ClassId, Vec<TypeDesc>),
}

impl<'m> Describer<'m> {
    pub(crate) fn new(tir: &'m TirModule) -> Self {
        Describer {
            tir,
            open: Vec::new(),
            receiver_class: None,
            substitutions: Vec::new(),
            uses_receiver: false,
            function: None,
            uses_type_args: false,
            scopes: Vec::new(),
            untokened: None,
            unreified_own: false,
        }
    }

    pub(crate) fn within(tir: &'m TirModule, receiver_class: Option<Arc<str>>) -> Self {
        Describer {
            receiver_class,
            ..Describer::new(tir)
        }
    }

    pub(crate) fn level_of(&self, class: &Arc<str>) -> u32 {
        let mut parent = self
            .tir
            .classes
            .iter()
            .find(|info| info.name == *class)
            .and_then(|info| info.parent);
        let mut level = 0;
        while let Some(info) = parent.and_then(|id| self.tir.class(id))
            && (level as usize) < self.tir.classes.len()
        {
            level += 1;
            parent = info.parent;
        }
        level
    }

    fn own_param(&mut self, scope: Option<usize>, index: u16, name: &str) -> TypeDesc {
        let Some(scope) = scope else {
            return TypeDesc::unclaimed(u32::from(index), name);
        };
        self.uses_type_args = true;
        TypeDesc::Param {
            owner: vn_core::type_desc::function_scope(scope as u32),
            index: u32::from(index),
            name: name.to_string(),
        }
    }

    fn scope_of(&self, owner: &ParamOwner) -> Option<usize> {
        self.scopes.iter().position(|scope| scope == owner)
    }

    fn param(&mut self, id: ParamId) -> TypeDesc {
        let Some(info) = self.tir.types.param(id) else {
            return TypeDesc::unclaimed(0, "?");
        };
        let owner = match &info.owner {
            ParamOwner::Type(owner) => owner.clone(),
            ParamOwner::Function(function) => {
                let scope = self
                    .scope_of(&info.owner)
                    .or_else(|| (self.function.as_deref() == Some(function.as_ref())).then_some(0));
                if scope.is_none() && self.untokened.as_deref() == Some(function.as_ref()) {
                    self.unreified_own = true;
                }
                return self.own_param(scope, info.index, &info.name);
            }
            ParamOwner::Member { of, name } => {
                let running = self.function.as_deref().is_some_and(|function| {
                    function
                        .strip_prefix(of.as_ref())
                        .and_then(|rest| rest.strip_prefix('.'))
                        == Some(name.as_ref())
                        || [
                            vn_core::extension_names::ExtensionKind::Method,
                            vn_core::extension_names::ExtensionKind::Getter,
                            vn_core::extension_names::ExtensionKind::Setter,
                        ]
                        .iter()
                        .any(|kind| function == kind.mangled(of, name))
                });
                let scope = self.scope_of(&info.owner).or_else(|| running.then_some(0));
                let untokened = self.untokened.as_deref().is_some_and(|function| {
                    function
                        .strip_prefix(of.as_ref())
                        .and_then(|rest| rest.strip_prefix('.'))
                        == Some(name.as_ref())
                });
                if scope.is_none() && untokened {
                    self.unreified_own = true;
                }
                return self.own_param(scope, info.index, &info.name);
            }
            ParamOwner::Closure(_) | ParamOwner::Extension(_) => {
                let scope = self.scope_of(&info.owner);
                return self.own_param(scope, info.index, &info.name);
            }
        };
        let (index, name) = (info.index, info.name.to_string());
        if let Some((_, args)) = self.substitutions.iter().rev().find(|(of, _)| *of == owner) {
            return args
                .get(usize::from(index))
                .cloned()
                .unwrap_or_else(|| TypeDesc::unclaimed(u32::from(index), &name));
        }
        if self.receiver_class.as_ref() != Some(&owner) {
            return TypeDesc::unclaimed(u32::from(index), &name);
        }
        self.uses_receiver = true;
        TypeDesc::Param {
            owner: self.level_of(&owner),
            index: u32::from(index),
            name,
        }
    }

    pub(crate) fn describe(&mut self, ty: BackendTy) -> Result<TypeDesc> {
        self.at(ty)
    }

    pub(crate) fn arguments(&mut self, args: vn_tir::TyListId) -> Result<Vec<TypeDesc>> {
        if !self.tir.types.contains_list(args) {
            return Ok(Vec::new());
        }
        self.tir
            .types
            .get_list(args)
            .to_vec()
            .into_iter()
            .map(|arg| self.at(arg))
            .collect()
    }

    pub(crate) fn bind_chain(
        &mut self,
        class: vn_tir::ClassId,
        described: &[TypeDesc],
    ) -> Result<usize> {
        let before = self.substitutions.len();
        let mut current = Some(class);
        let mut args: Vec<TypeDesc> = described.to_vec();
        let mut visited = 0;
        while let Some(id) = current
            && visited <= self.tir.classes.len()
            && let Some(info) = self.tir.class(id)
        {
            let parent_args = info.parent_args.clone();
            let parent = info.parent;
            let name = info.name.clone();
            if !args.is_empty() {
                self.substitutions.push((name, args));
            }
            args = parent_args
                .into_iter()
                .map(|arg| self.at(arg))
                .collect::<Result<_>>()?;
            current = parent;
            visited += 1;
        }
        Ok(self.substitutions.len() - before)
    }

    fn home(&self, origin: Option<&Arc<str>>) -> ClassRef {
        ClassRef::Home(origin.unwrap_or(&self.tir.source_file).replace('\\', "/"))
    }
}
