use vn_core::ast::decorator_kind::{BuiltinDecoratorKind, DecoratorTarget};
use vn_core::ast::{AstArena, Decorator};
use vn_core::AtomInterner;

use crate::{ContractError, Kind};

fn target_of(kind: Kind) -> DecoratorTarget {
    match kind {
        Kind::Function => DecoratorTarget::Function,
        Kind::Method | Kind::StaticMethod => DecoratorTarget::Method,
        Kind::Getter | Kind::StaticGetter => DecoratorTarget::Getter,
        Kind::Constructor => DecoratorTarget::Constructor,
        Kind::Property => DecoratorTarget::Property,
    }
}

pub(crate) fn check_placement(
    kind: Kind,
    decorators: &[Decorator],
    arena: &AstArena,
    interner: &AtomInterner,
) -> Result<(), ContractError> {
    let target = target_of(kind);
    for d in decorators {
        let found = vn_core::ast::decorators::decorator_parts(arena, d.expression)
            .and_then(|(head, _)| BuiltinDecoratorKind::of(interner.resolve(head)));
        let Some(found) = found else {
            continue;
        };
        if !found.supports(target) {
            return Err(ContractError::BadDecorator(format!(
                "`@{}` is only supported on functions, not on this contract member",
                found.name(),
            )));
        }
    }
    Ok(())
}

pub(crate) fn throws(
    kind: Kind,
    decorators: &[Decorator],
    arena: &AstArena,
    interner: &AtomInterner,
) -> Result<Vec<String>, ContractError> {
    check_placement(kind, decorators, arena, interner)?;
    vn_core::ast::decorators::throws_labels(arena, interner, decorators)
        .map_err(ContractError::BadDecorator)
}

pub(crate) fn capability(
    kind: Kind,
    decorators: &[Decorator],
    arena: &AstArena,
    interner: &AtomInterner,
) -> Result<Option<Vec<String>>, ContractError> {
    check_placement(kind, decorators, arena, interner)?;
    vn_core::ast::decorators::capability_labels(arena, interner, decorators)
        .map_err(ContractError::BadDecorator)
}
