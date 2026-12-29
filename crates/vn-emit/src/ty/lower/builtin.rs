use super::*;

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

pub(super) fn lower_builtin(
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
        (BuiltinType::Array, [el]) => BackendTy::Array(lower(el, tt), Elements::Exact),
        (BuiltinType::ReadonlyArray, [el]) => BackendTy::Array(lower(el, tt), Elements::Covariant),
        (BuiltinType::Task, [result]) => BackendTy::Task(lower(result, tt)),
        (BuiltinType::GeneratorCursor, [yielded]) => BackendTy::GeneratorCursor(lower(yielded, tt)),
        (BuiltinType::AsyncGeneratorCursor, [yielded]) => {
            BackendTy::AsyncGeneratorCursor(lower(yielded, tt))
        }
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
            | BuiltinType::GeneratorCursor
            | BuiltinType::AsyncGeneratorCursor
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
