use vn_core::{NumKind, TypeDesc, TypeLiteral, Variance};
use vn_types::ClassObj;

fn base_of(literal: &TypeLiteral<String>) -> TypeDesc {
    match literal {
        TypeLiteral::Int(_) => TypeDesc::Num(NumKind::INT),
        TypeLiteral::Bool(_) => TypeDesc::Bool,
        TypeLiteral::Char(_) => TypeDesc::Char,
        TypeLiteral::Str(_) => TypeDesc::Str,
    }
}

fn derives(held: u32, wanted: u32) -> bool {
    let mut current = ClassObj::find_by_id(held);
    while let Some(class) = current {
        if class.id == wanted {
            return true;
        }
        current = class.superclass.borrow().clone();
    }
    false
}

fn implements(held: u32, key: &str) -> bool {
    let mut current = ClassObj::find_by_id(held);
    while let Some(class) = current {
        if class
            .layout
            .borrow()
            .implements
            .iter()
            .any(|declared| declared.as_ref() == key)
        {
            return true;
        }
        current = class.superclass.borrow().clone();
    }
    false
}

fn variance_at(class: u32, index: usize) -> Variance {
    ClassObj::find_by_id(class)
        .and_then(|class| class.layout.borrow().type_variance.get(index).copied())
        .unwrap_or(Variance::Invariant)
}

pub(crate) fn arguments_fit(class: u32, held: &[TypeDesc], wanted: &[TypeDesc]) -> bool {
    held.len() == wanted.len()
        && held
            .iter()
            .zip(wanted)
            .enumerate()
            .all(|(index, (held, wanted))| match variance_at(class, index) {
                Variance::Invariant => held.equivalent(wanted),
                Variance::Covariant => is_subtype(held, wanted),
                Variance::Contravariant => is_subtype(wanted, held),
            })
}

fn parameters_accept(given: &TypeDesc, accepted: &TypeDesc) -> bool {
    match (given, accepted) {
        (
            TypeDesc::Args {
                fixed: given_fixed,
                rest: given_rest,
            },
            TypeDesc::Args {
                fixed: accepted_fixed,
                rest: accepted_rest,
            },
        ) => {
            given_fixed.len() == accepted_fixed.len()
                && given_fixed
                    .iter()
                    .zip(accepted_fixed)
                    .all(|(given, accepted)| is_subtype(given, accepted))
                && match (given_rest, accepted_rest) {
                    (Some(given), Some(accepted)) => is_subtype(given, accepted),
                    (None, None) => true,
                    (Some(_), None) | (None, Some(_)) => false,
                }
        }
        (given, accepted) => given.equivalent(accepted),
    }
}

pub(crate) fn is_subtype(held: &TypeDesc, wanted: &TypeDesc) -> bool {
    if held.equivalent(wanted) {
        return true;
    }
    match (held, wanted) {
        (_, TypeDesc::Any) => true,
        (TypeDesc::Any, _) => false,
        (TypeDesc::Union(members), _) => members.iter().all(|member| is_subtype(member, wanted)),
        (TypeDesc::Nullable(inner), _) => {
            is_subtype(inner, wanted) && is_subtype(&TypeDesc::Null, wanted)
        }
        (_, TypeDesc::Nullable(inner)) => matches!(held, TypeDesc::Null) || is_subtype(held, inner),
        (_, TypeDesc::Union(members)) => members.iter().any(|member| is_subtype(held, member)),
        (TypeDesc::Literal(literal), _) => is_subtype(&base_of(literal), wanted),
        (TypeDesc::Unique { .. }, _) | (_, TypeDesc::Unique { .. }) => false,
        (
            TypeDesc::Class {
                class: held_class,
                args: held_args,
                ..
            },
            TypeDesc::Class {
                class: wanted_class,
                args: wanted_args,
                ..
            },
        ) => match (held_class.id(), wanted_class.id()) {
            (Some(held), Some(wanted)) => {
                derives(held, wanted)
                    && (wanted_args.is_empty()
                        || (held == wanted && arguments_fit(wanted, held_args, wanted_args)))
            }
            (None, _) | (_, None) => false,
        },
        (
            TypeDesc::Enum {
                class: held_enum,
                args: held_args,
                ..
            },
            TypeDesc::Enum {
                class: wanted_enum,
                args: wanted_args,
                ..
            },
        ) => match (held_enum.id(), wanted_enum.id()) {
            (Some(held), Some(wanted)) => {
                held == wanted
                    && (wanted_args.is_empty() || arguments_fit(wanted, held_args, wanted_args))
            }
            (None, _) | (_, None) => false,
        },
        (
            TypeDesc::Callable {
                params: held_params,
                ret: held_ret,
            },
            TypeDesc::Callable {
                params: wanted_params,
                ret: wanted_ret,
            },
        ) => parameters_accept(wanted_params, held_params) && is_subtype(held_ret, wanted_ret),
        (
            TypeDesc::Handle {
                kind: held_kind,
                element: held_element,
            },
            TypeDesc::Handle {
                kind: wanted_kind,
                element: wanted_element,
            },
        ) => held_kind == wanted_kind && is_subtype(held_element, wanted_element),
        (
            TypeDesc::Class { class, .. } | TypeDesc::Enum { class, .. },
            TypeDesc::Interface { key, .. },
        ) => class.id().is_some_and(|id| implements(id, key)),
        (TypeDesc::Null, _)
        | (TypeDesc::Num(_), _)
        | (TypeDesc::Bool, _)
        | (TypeDesc::Char, _)
        | (TypeDesc::Str, _)
        | (TypeDesc::Bytes, _)
        | (TypeDesc::Decimal, _)
        | (TypeDesc::BigInt, _)
        | (TypeDesc::Callable { .. }, _)
        | (TypeDesc::Handle { .. }, _)
        | (TypeDesc::Kind(_), _)
        | (TypeDesc::Array(_), _)
        | (TypeDesc::Map(..), _)
        | (TypeDesc::Set(_), _)
        | (TypeDesc::Tuple(_), _)
        | (TypeDesc::Class { .. }, _)
        | (TypeDesc::Enum { .. }, _)
        | (TypeDesc::Args { .. }, _)
        | (TypeDesc::Object(_), _)
        | (TypeDesc::Interface { .. }, _)
        | (TypeDesc::Enclosing { .. }, _)
        | (TypeDesc::Param { .. }, _)
        | (TypeDesc::Instance(_), _) => false,
    }
}
