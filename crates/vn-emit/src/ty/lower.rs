use super::resolve::NameResolver;
use super::signature::lower_signature;
use super::union::lower_union;
use vn_core::{AtomInterner, BuiltinType, LangPrimitive, TypeKind};
use vn_sem::types::{CheckerTyTable, Type};
use vn_tir::{BackendTy, DynReason, Elements, TyTable};
mod builtin;
pub use builtin::*;
mod shapes;
use shapes::*;

pub(super) const NEVER_TY: vn_tir::TyId = vn_tir::TyId(0);

pub const NULL_TY: BackendTy = BackendTy::Nullable(NEVER_TY);

pub fn lower_type(
    ty: &Type,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> BackendTy {
    if let Some((index, shape)) = names.nominal_shape(*ty) {
        return lower_nominal_shape(index, shape, table, interner, tt, names);
    }
    match ty.builtin_of(table) {
        Some(b) if b != BuiltinType::Array => lower_builtin(b, ty, table, interner, tt, names),
        Some(_) | None => lower_kind(&table.get(ty.0), table, interner, tt, names),
    }
}

fn bare() -> BackendTy {
    BackendTy::Dynamic(DynReason::Declared)
}

fn interface() -> BackendTy {
    BackendTy::Dynamic(DynReason::Declared)
}

fn interface_shape(shape: vn_tir::ShapeId) -> BackendTy {
    BackendTy::Dynamic(DynReason::Interface(shape))
}

fn resolve_named(name: &str, names: &dyn NameResolver) -> Option<BackendTy> {
    names
        .class_id(name)
        .map(BackendTy::class)
        .or_else(|| names.enum_id(name).map(BackendTy::enumeration))
}

fn resolve_type_ref(
    name: vn_core::Atom,
    origin: Option<vn_core::Atom>,
    interner: &AtomInterner,
    names: &dyn NameResolver,
) -> Option<BackendTy> {
    let name = interner.resolve(name);
    match origin
        .and_then(|o| interner.try_resolve(o))
        .filter(|o| !names.is_local_origin(o))
    {
        Some(origin) => names
            .foreign_class_id(name, origin)
            .map(BackendTy::class)
            .or_else(|| {
                names
                    .foreign_enum_id(name, origin)
                    .map(BackendTy::enumeration)
            }),
        None => resolve_named(name, names),
    }
}

fn lower_alias(
    name: &str,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> BackendTy {
    if let Some(param) = tt.param_in_scope(name) {
        return param;
    }
    if names.is_type_param(name) {
        return BackendTy::Dynamic(DynReason::Generic);
    }
    let Some(target) = names.alias(name) else {
        return interface();
    };
    lower_through_alias(name, target, table, interner, tt, names)
}

fn lower_through_alias(
    name: &str,
    target: Type,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> BackendTy {
    let is_union = matches!(table.get(target.0), TypeKind::Union(_));
    if is_union && let Some(id) = tt.reference_named_union(name) {
        return BackendTy::Dynamic(DynReason::Union(id));
    }
    if !tt.enter_alias(name) {
        return interface();
    }
    if is_union {
        tt.reserve_named_union(name);
    }
    let lowered = lower_type(&target, table, interner, tt, names);
    tt.leave_alias();
    lowered
}

fn lower_kind(
    kind: &vn_sem::types::InternedTypeKind,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> BackendTy {
    match *kind {
        TypeKind::Primitive(p) => lower_primitive(p),
        TypeKind::Unique(name, origin, p) => {
            let scoped = match origin {
                Some(origin) if !names.is_local_origin(interner.resolve(origin)) => {
                    format!(
                        "{}::{}",
                        interner.resolve(origin).replace('\\', "/"),
                        interner.resolve(name)
                    )
                }
                Some(_) | None => interner.resolve(name).to_string(),
            };
            let base = match lower_primitive(p) {
                BackendTy::Num(kind) => vn_tir::UniqueBase::Num(kind),
                BackendTy::Bool => vn_tir::UniqueBase::Bool,
                BackendTy::Char => vn_tir::UniqueBase::Char,
                BackendTy::Str => vn_tir::UniqueBase::Str,
                other @ BackendTy::Literal(_)
                | other @ BackendTy::Unique(..)
                | other @ BackendTy::Bytes
                | other @ BackendTy::Decimal
                | other @ BackendTy::BigInt
                | other @ BackendTy::Array(..)
                | other @ BackendTy::Map(..)
                | other @ BackendTy::Set(_)
                | other @ BackendTy::Range(_)
                | other @ BackendTy::ClassObject(_)
                | other @ BackendTy::GeneratorCursor(_)
                | other @ BackendTy::AsyncGeneratorCursor(_)
                | other @ BackendTy::Task(_)
                | other @ BackendTy::TaskHandle(_)
                | other @ BackendTy::Tuple(_)
                | other @ BackendTy::Class(..)
                | other @ BackendTy::Record(_)
                | other @ BackendTy::Enum(..)
                | other @ BackendTy::Fn(_)
                | other @ BackendTy::Nullable(_)
                | other @ BackendTy::Void
                | other @ BackendTy::Never
                | other @ BackendTy::Dynamic(_) => {
                    unreachable!("a unique type is made of a primitive, not of {other:?}")
                }
            };
            BackendTy::Unique(tt.intern_unique(&scoped), base)
        }
        TypeKind::Literal(l) => BackendTy::Literal(match l {
            vn_core::TypeLiteral::Int(n) => vn_core::TypeLiteral::Int(n),
            vn_core::TypeLiteral::Bool(b) => vn_core::TypeLiteral::Bool(b),
            vn_core::TypeLiteral::Char(c) => vn_core::TypeLiteral::Char(c),
            vn_core::TypeLiteral::Str(s) => {
                vn_core::TypeLiteral::Str(tt.intern_literal_str(interner.resolve(s)))
            }
        }),

        TypeKind::Array(el) => {
            let inner = lower_type(&Type::resolved(el), table, interner, tt, names);
            BackendTy::Array(tt.intern(inner), Elements::Exact)
        }

        TypeKind::Tuple(els) => {
            let lowered: Vec<BackendTy> = table
                .get_list(els)
                .iter()
                .map(|e| lower_type(&Type::resolved(*e), table, interner, tt, names))
                .collect();
            BackendTy::Tuple(tt.intern_list(&lowered))
        }

        TypeKind::Named(name, origin) => {
            let local = origin
                .and_then(|o| interner.try_resolve(o))
                .is_none_or(|o| names.is_local_origin(o));
            if local && let Some(param) = tt.param_in_scope(interner.resolve(name)) {
                return param;
            }
            match resolve_type_ref(name, origin, interner, names) {
                None if local || names.alias(interner.resolve(name)).is_some() => {
                    lower_alias(interner.resolve(name), table, interner, tt, names)
                }
                None if names.is_type_param(interner.resolve(name)) => {
                    BackendTy::Dynamic(DynReason::Generic)
                }
                None => interface(),
                Some(resolved) => resolved,
            }
        }

        TypeKind::Generic(name, args, origin) => {
            match resolve_type_ref(name, origin, interner, names) {
                Some(BackendTy::Class(class, _)) => {
                    BackendTy::Class(class, lower_args(args, table, interner, tt, names))
                }
                Some(BackendTy::Enum(id, _)) => {
                    BackendTy::Enum(id, lower_args(args, table, interner, tt, names))
                }
                Some(resolved) => resolved,
                None => interface(),
            }
        }

        TypeKind::EnumVariant { enum_name, .. } => names
            .enum_id(interner.resolve(enum_name))
            .map(BackendTy::enumeration)
            .unwrap_or_else(interface),

        TypeKind::Union(members) => lower_union(members, table, interner, tt, names),

        TypeKind::Record(members) => {
            let members = table.get_object_members(members);
            lower_shape(members, table, interner, tt, names, BackendTy::Record)
        }
        TypeKind::Interface(members) => {
            let members = table.get_object_members(members);
            lower_shape(members, table, interner, tt, names, interface_shape)
        }
        TypeKind::Fn(function) => {
            let function = table.get_function(function);
            BackendTy::Fn(lower_signature(
                &function.params,
                function.return_type,
                table,
                interner,
                tt,
                names,
            ))
        }

        TypeKind::TypePredicate { asserts: true, .. } => BackendTy::Void,
        TypeKind::TypePredicate { asserts: false, .. } => BackendTy::Bool,

        TypeKind::This => BackendTy::Dynamic(DynReason::Generic),
    }
}

fn lower_args(
    args: vn_sem::types::TyListId,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> vn_tir::TyListId {
    let lowered: Vec<BackendTy> = table
        .get_list(args)
        .iter()
        .map(|arg| lower_type(&Type::resolved(*arg), table, interner, tt, names))
        .collect();
    tt.intern_list(&lowered)
}
