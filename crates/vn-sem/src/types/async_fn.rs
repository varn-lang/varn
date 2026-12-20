use super::{CheckerTyTable, Type};
use vn_core::{BuiltinType, CoreSequence, TypeKind};

pub fn async_fn_return(ret: Type, is_async: bool, table: &mut CheckerTyTable) -> Type {
    if !is_async || ret.is_error() || is_awaitable(&ret, table) {
        return ret;
    }
    Type::builtin(BuiltinType::Task, vec![ret], table)
}

pub fn callable_return(
    declared: Option<Type>,
    is_async: bool,
    is_generator: bool,
    table: &mut CheckerTyTable,
) -> Type {
    if is_generator {
        declared_generator(declared.unwrap_or(Type::Unknown), is_async, table)
    } else {
        async_fn_return(declared.unwrap_or(Type::Void), is_async, table)
    }
}

pub fn yielded_by(declared: Type, table: &CheckerTyTable) -> Type {
    declared.core_sequence_element(table).unwrap_or(declared)
}

pub fn declared_generator(declared: Type, is_async: bool, table: &mut CheckerTyTable) -> Type {
    let yielded = yielded_by(declared, table);
    generator_of(yielded, is_async, table)
}

pub fn generator_of(yielded: Type, is_async: bool, table: &mut CheckerTyTable) -> Type {
    Type::generic_with_origin(
        CoreSequence::for_async(is_async).name(),
        vec![yielded],
        Some(std::sync::Arc::from(CoreSequence::MODULE)),
        table,
    )
}

pub fn is_awaitable(ty: &Type, table: &CheckerTyTable) -> bool {
    matches!(table.get(ty.0), TypeKind::Generic(_, args, _) if table.get_list(args).len() == 1)
        && matches!(
            ty.builtin_of(table),
            Some(BuiltinType::Task | BuiltinType::TaskHandle)
        )
}

pub fn awaited(ty: &Type, table: &CheckerTyTable) -> Type {
    match table.get(ty.0) {
        TypeKind::Generic(_, args, _) if is_awaitable(ty, table) => {
            Type::resolved(table.get_list(args)[0])
        }
        TypeKind::Primitive(_)
        | TypeKind::Unique(..)
        | TypeKind::Literal(_)
        | TypeKind::This
        | TypeKind::Array(_)
        | TypeKind::Union(_)
        | TypeKind::Tuple(_)
        | TypeKind::Named(..)
        | TypeKind::Generic(..)
        | TypeKind::Fn(_)
        | TypeKind::Record(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => *ty,
    }
}
