use super::members::variant_payload_types;
use super::resolve::resolve_atom;
use crate::bind::BindView;
use crate::types::{
    CheckerTyId, CheckerTyTable, ClassMemberKind, DeclKind, ObjectTypeMember, Type, TypeContext,
};
use rustc_hash::FxHashSet;
use std::sync::Arc;
use vn_core::{Atom, BuiltinType, TypeKind};

pub fn defers_open_types(
    ty: Type,
    open: &[Arc<str>],
    bind: &BindView,
    table: &CheckerTyTable,
) -> bool {
    Search {
        open,
        bind,
        table,
        nominals: &mut FxHashSet::default(),
    }
    .defers(ty.0)
}

struct Search<'a> {
    open: &'a [Arc<str>],
    bind: &'a BindView<'a>,
    table: &'a CheckerTyTable,
    nominals: &'a mut FxHashSet<(String, Vec<Arc<str>>)>,
}

impl Search<'_> {
    fn is_open(&self, ty: CheckerTyId) -> bool {
        let TypeKind::Named(name, None) = self.table.get(ty) else {
            return false;
        };
        resolve_atom(Some(self.bind), name)
            .is_some_and(|text| self.open.iter().any(|param| **param == *text))
    }

    fn mentions(&self, ty: CheckerTyId) -> bool {
        self.is_open(ty)
            || self
                .children(ty)
                .into_iter()
                .any(|part| self.mentions(part))
    }

    fn builds(&self, ty: CheckerTyId) -> bool {
        match self.table.get(ty) {
            TypeKind::Union(list) => self
                .table
                .get_list(list)
                .iter()
                .any(|part| self.builds(*part)),
            TypeKind::Named(..) => false,
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::Generic(..)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => self.mentions(ty),
        }
    }

    fn children(&self, ty: CheckerTyId) -> Vec<CheckerTyId> {
        match self.table.get(ty) {
            TypeKind::Array(element) => vec![element],
            TypeKind::Union(list) | TypeKind::Tuple(list) | TypeKind::Generic(_, list, _) => {
                self.table.get_list(list).to_vec()
            }
            TypeKind::Fn(id) => {
                let function = self.table.get_function(id);
                function
                    .params
                    .iter()
                    .map(|param| param.ty)
                    .chain([function.return_type])
                    .collect()
            }
            TypeKind::Record(members) | TypeKind::Interface(members) => self
                .table
                .get_object_members(members)
                .iter()
                .flat_map(|member| match member {
                    ObjectTypeMember::Property { ty, .. } => vec![*ty],
                    ObjectTypeMember::Method {
                        params,
                        return_type,
                        ..
                    }
                    | ObjectTypeMember::Callable {
                        params,
                        return_type,
                        ..
                    } => params
                        .iter()
                        .map(|param| param.ty)
                        .chain([*return_type])
                        .collect(),
                })
                .collect(),
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Named(..)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => Vec::new(),
        }
    }

    fn defers(&mut self, ty: CheckerTyId) -> bool {
        match self.table.get(ty) {
            TypeKind::Fn(_) => self.children(ty).into_iter().any(|part| self.builds(part)),
            TypeKind::Record(members) | TypeKind::Interface(members) => {
                let members = self.table.get_object_members(members).to_vec();
                members.iter().any(|member| match member {
                    ObjectTypeMember::Property { ty, .. } => self.defers(*ty),
                    ObjectTypeMember::Method {
                        params,
                        return_type,
                        ..
                    }
                    | ObjectTypeMember::Callable {
                        params,
                        return_type,
                        ..
                    } => {
                        self.builds(*return_type)
                            || params.iter().any(|param| self.builds(param.ty))
                    }
                })
            }
            TypeKind::Array(_) | TypeKind::Union(_) | TypeKind::Tuple(_) => {
                self.children(ty).into_iter().any(|part| self.defers(part))
            }
            TypeKind::Generic(name, list, origin) => {
                let args = self.table.get_list(list).to_vec();
                self.nominal_defers(name, origin, &args)
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Named(..)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => false,
        }
    }

    fn nominal_defers(&mut self, name: Atom, origin: Option<Atom>, args: &[CheckerTyId]) -> bool {
        match BuiltinType::identify(name, origin) {
            Some(
                BuiltinType::Task
                | BuiltinType::TaskHandle
                | BuiltinType::GeneratorCursor
                | BuiltinType::AsyncGeneratorCursor,
            ) => return args.iter().any(|arg| self.builds(*arg)),
            Some(
                BuiltinType::Array
                | BuiltinType::ReadonlyArray
                | BuiltinType::Map
                | BuiltinType::ReadonlyMap
                | BuiltinType::Set
                | BuiltinType::ReadonlySet
                | BuiltinType::Range
                | BuiltinType::Bytes
                | BuiltinType::Class,
            ) => return args.iter().any(|arg| self.defers(*arg)),
            None => {}
        }
        if args.iter().any(|arg| self.defers(*arg)) {
            return true;
        }
        if !args.iter().any(|arg| self.mentions(*arg)) {
            return false;
        }
        let Some(name) = resolve_atom(Some(self.bind), name) else {
            return true;
        };
        let origin = origin.and_then(|origin| resolve_atom(Some(self.bind), origin));
        self.members_defer(&name, origin.as_deref(), args)
    }

    fn members_defer(&mut self, name: &str, origin: Option<&str>, args: &[CheckerTyId]) -> bool {
        let Some(params) = self.bind.type_param_names(name, origin) else {
            return true;
        };
        let reached: Vec<Arc<str>> = params
            .into_iter()
            .zip(args)
            .filter(|(_, arg)| self.mentions(**arg))
            .map(|(param, _)| param)
            .collect();
        if !self.nominals.insert((name.to_owned(), reached.clone())) {
            return false;
        }
        let variants = self.bind.type_members(DeclKind::Enum, name, origin);
        let is_enum = variants.is_some();
        let Some(members) =
            variants.or_else(|| self.bind.type_members(DeclKind::Class, name, origin))
        else {
            return true;
        };
        let owner = self.bind.foreign(origin);
        let view = owner
            .as_ref()
            .map(|owner| BindView::new(owner, self.bind.resolver));
        let parents = self.bind.class_parent(name, origin);
        let mut inside = Search {
            open: &reached,
            bind: view.as_ref().unwrap_or(self.bind),
            table: owner.as_ref().map_or(self.table, |owner| &*owner.ty_table),
            nominals: &mut *self.nominals,
        };
        let held = members
            .iter()
            .filter(|member| !member.is_static && member.kind == ClassMemberKind::Property)
            .any(|member| {
                if is_enum {
                    return variant_payload_types(member, inside.table)
                        .into_iter()
                        .any(|field| inside.defers(field.0));
                }
                inside.defers(member.ty.0)
            });
        held || parents.is_some_and(|parent| {
            let args: Vec<CheckerTyId> = parent.args.iter().map(|arg| arg.0).collect();
            args.iter().any(|arg| inside.mentions(*arg))
                && inside.members_defer(&parent.name, parent.origin.as_deref(), &args)
        })
    }
}
