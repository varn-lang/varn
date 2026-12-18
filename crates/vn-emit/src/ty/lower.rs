use super::resolve::NameResolver;
use super::signature::lower_signature;
use super::union::lower_union;
use vn_core::{AtomInterner, BuiltinType, LangPrimitive, TypeKind};
use vn_sem::types::{CheckerTyTable, Type};
use vn_tir::{BackendTy, DynReason, TyTable};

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

fn lower_nominal_shape(
    index: usize,
    shape: &vn_sem::output::ResolvedShape,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> BackendTy {
    let shape_ty: fn(vn_tir::ShapeId) -> BackendTy = match shape.kind {
        vn_sem::output::ShapeKind::Interface => interface_shape,
        vn_sem::output::ShapeKind::Record => BackendTy::Record,
    };
    if let Some(id) = tt.named_shape(index) {
        return shape_ty(id);
    }
    let id = tt.reserve_named_shape(index, shape.name.clone(), shape.interface.clone());
    let fields = shape
        .fields
        .iter()
        .map(|p| vn_tir::ShapeField {
            name: p.name.clone(),
            ty: lower_type(&p.ty, table, interner, tt, names),
            optional: p.is_optional,
            readonly: p.is_readonly,
        })
        .collect();
    tt.fill_named_shape(id, fields);
    shape_ty(id)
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
                | other @ BackendTy::Array(_)
                | other @ BackendTy::Map(..)
                | other @ BackendTy::Set(_)
                | other @ BackendTy::Range(_)
                | other @ BackendTy::ClassObject(_)
                | other @ BackendTy::Generator(_)
                | other @ BackendTy::AsyncGenerator(_)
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
            BackendTy::Array(tt.intern(inner))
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

fn is_plain_shape(members: &[vn_sem::types::ObjectTypeMember]) -> bool {
    use vn_sem::types::ObjectTypeMember as Member;
    members.iter().all(|m| match m {
        Member::Property { .. } | Member::Method { .. } => true,
        Member::Callable { .. } => false,
    })
}

fn shape_fields(
    members: &[vn_sem::types::ObjectTypeMember],
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> Vec<vn_tir::ShapeField> {
    use vn_sem::types::ObjectTypeMember as Member;
    let mut fields = Vec::with_capacity(members.len());
    for member in members {
        match member {
            Member::Property {
                name,
                ty,
                optional,
                readonly,
            } => fields.push(vn_tir::ShapeField {
                name: name.clone(),
                ty: lower_type(&Type::resolved(*ty), table, interner, tt, names),
                optional: *optional,
                readonly: *readonly,
            }),
            Member::Method {
                name,
                params,
                return_type,
                optional,
                ..
            } => fields.push(vn_tir::ShapeField {
                name: name.clone(),
                ty: BackendTy::Fn(lower_signature(
                    params,
                    *return_type,
                    table,
                    interner,
                    tt,
                    names,
                )),
                optional: *optional,
                readonly: true,
            }),
            Member::Callable { .. } => {}
        }
    }
    fields
}

fn lower_shape(
    members: &[vn_sem::types::ObjectTypeMember],
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
    shape_ty: fn(vn_tir::ShapeId) -> BackendTy,
) -> BackendTy {
    if !is_plain_shape(members) {
        return BackendTy::Dynamic(DynReason::IndexSignature);
    }
    let fields = shape_fields(members, table, interner, tt, names);
    shape_ty(tt.intern_shape(fields))
}

pub fn lower_primitive(p: LangPrimitive) -> BackendTy {
    match p {
        LangPrimitive::Num(k) => BackendTy::Num(k),
        LangPrimitive::Bool => BackendTy::Bool,
        LangPrimitive::Char => BackendTy::Char,
        LangPrimitive::Str => BackendTy::Str,
        LangPrimitive::Decimal => BackendTy::Decimal,
        LangPrimitive::BigInt => BackendTy::BigInt,
        LangPrimitive::Void => BackendTy::Void,
        LangPrimitive::Never => BackendTy::Never,
        LangPrimitive::Null => NULL_TY,
        LangPrimitive::Unknown => BackendTy::Dynamic(DynReason::Declared),
        LangPrimitive::Undetermined => BackendTy::Dynamic(DynReason::Opaque),
        LangPrimitive::Error => unreachable!("a module with type errors never reaches emission"),
    }
}

fn lower_builtin(
    b: BuiltinType,
    ty: &Type,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> BackendTy {
    let args: Vec<Type> = match table.get(ty.0) {
        TypeKind::Generic(_, list, _) => table
            .get_list(list)
            .iter()
            .map(|&id| Type::resolved(id))
            .collect(),
        TypeKind::Array(el) => vec![Type::resolved(el)],
        TypeKind::Named(..)
        | TypeKind::Primitive(_)
        | TypeKind::Unique(..)
        | TypeKind::Literal(_)
        | TypeKind::This
        | TypeKind::Union(_)
        | TypeKind::Tuple(_)
        | TypeKind::Fn(_)
        | TypeKind::Record(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => vec![],
    };
    let lower = |t: &Type, tt: &mut TyTable| {
        let lowered = lower_type(t, table, interner, tt, names);
        tt.intern(lowered)
    };
    match (b, args.as_slice()) {
        (BuiltinType::Map | BuiltinType::ReadonlyMap, [k, v]) => {
            BackendTy::Map(lower(k, tt), lower(v, tt))
        }
        (BuiltinType::Map | BuiltinType::ReadonlyMap, _) => {
            let d = tt.intern(bare());
            BackendTy::Map(d, d)
        }
        (BuiltinType::Set | BuiltinType::ReadonlySet, [el]) => BackendTy::Set(lower(el, tt)),
        (BuiltinType::Set | BuiltinType::ReadonlySet, _) => BackendTy::Set(tt.intern(bare())),
        (BuiltinType::Array | BuiltinType::ReadonlyArray, [el]) => BackendTy::Array(lower(el, tt)),
        (BuiltinType::Task, [result]) => BackendTy::Task(lower(result, tt)),
        (BuiltinType::Generator, [yielded]) => BackendTy::Generator(lower(yielded, tt)),
        (BuiltinType::AsyncGenerator, [yielded]) => BackendTy::AsyncGenerator(lower(yielded, tt)),
        (BuiltinType::TaskHandle, [result]) => BackendTy::TaskHandle(lower(result, tt)),
        (BuiltinType::Range, [bound]) => BackendTy::Range(lower(bound, tt)),
        (BuiltinType::Class, [instance]) => BackendTy::ClassObject(lower(instance, tt)),
        (BuiltinType::Bytes, _) => BackendTy::Bytes,
        (
            BuiltinType::Array
            | BuiltinType::ReadonlyArray
            | BuiltinType::Range
            | BuiltinType::Task
            | BuiltinType::TaskHandle
            | BuiltinType::Generator
            | BuiltinType::AsyncGenerator
            | BuiltinType::Class,
            _,
        ) => bare(),
    }
}

pub fn prime(tt: &mut TyTable) {
    let id = tt.intern(BackendTy::Never);
    debug_assert_eq!(id, NEVER_TY);
    let empty = tt.intern_signature(vn_tir::Signature {
        params: vec![],
        return_ty: BackendTy::Void,
        has_rest: false,
    });
    debug_assert_eq!(empty, vn_tir::SigId(0));
}
