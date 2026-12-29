use super::*;

pub(crate) fn param_contract(tir: &TirModule, f: &TirFunction) -> Result<Option<ParamContract>> {
    let defaulted = crate::from_tir::build::defaulted_param_mask(&f.body, f.params.len());
    let mut describer = Describer::new(tir);
    let hidden = f.type_args_param.map(|at| at as usize);
    let declared: Vec<BackendTy> = f
        .params
        .iter()
        .enumerate()
        .filter(|(at, _)| Some(*at) != hidden)
        .map(|(_, ty)| *ty)
        .collect();
    let declared_defaulted: Vec<bool> = defaulted
        .iter()
        .enumerate()
        .filter(|(at, _)| Some(*at) != hidden)
        .map(|(_, defaulted)| *defaulted)
        .collect();
    let mut fixed: Vec<TypeDesc> = declared
        .iter()
        .zip(&declared_defaulted)
        .map(|(ty, defaulted)| {
            let desc = describer.describe(*ty)?;
            Ok(match desc {
                TypeDesc::Any
                | TypeDesc::Param { .. }
                | TypeDesc::Instance(_)
                | TypeDesc::Nullable(_)
                | TypeDesc::Null => desc,
                required @ TypeDesc::Literal(_)
                | required @ TypeDesc::Unique { .. }
                | required @ TypeDesc::Num(_)
                | required @ TypeDesc::Bool
                | required @ TypeDesc::Char
                | required @ TypeDesc::Str
                | required @ TypeDesc::Bytes
                | required @ TypeDesc::Decimal
                | required @ TypeDesc::BigInt
                | required @ TypeDesc::Callable { .. }
                | required @ TypeDesc::Handle { .. }
                | required @ TypeDesc::Kind(_)
                | required @ TypeDesc::Array(_)
                | required @ TypeDesc::Map(_, _)
                | required @ TypeDesc::Set(_)
                | required @ TypeDesc::Tuple(_)
                | required @ TypeDesc::Class { .. }
                | required @ TypeDesc::Enum { .. }
                | required @ TypeDesc::Args { .. }
                | required @ TypeDesc::Object(_)
                | required @ TypeDesc::Interface { .. }
                | required @ TypeDesc::Union(_)
                | required @ TypeDesc::Enclosing { .. }
                    if *defaulted =>
                {
                    TypeDesc::Nullable(Box::new(required))
                }
                required @ TypeDesc::Literal(_)
                | required @ TypeDesc::Unique { .. }
                | required @ TypeDesc::Num(_)
                | required @ TypeDesc::Bool
                | required @ TypeDesc::Char
                | required @ TypeDesc::Str
                | required @ TypeDesc::Bytes
                | required @ TypeDesc::Decimal
                | required @ TypeDesc::BigInt
                | required @ TypeDesc::Callable { .. }
                | required @ TypeDesc::Handle { .. }
                | required @ TypeDesc::Kind(_)
                | required @ TypeDesc::Array(_)
                | required @ TypeDesc::Map(_, _)
                | required @ TypeDesc::Set(_)
                | required @ TypeDesc::Tuple(_)
                | required @ TypeDesc::Class { .. }
                | required @ TypeDesc::Enum { .. }
                | required @ TypeDesc::Args { .. }
                | required @ TypeDesc::Object(_)
                | required @ TypeDesc::Interface { .. }
                | required @ TypeDesc::Union(_)
                | required @ TypeDesc::Enclosing { .. } => required,
            })
        })
        .collect::<Result<_>>()?;
    let rest = match (f.has_rest, declared.last()) {
        (true, Some(BackendTy::Array(el, _))) => {
            fixed.pop();
            Some(describer.of(*el)?)
        }
        (true, Some(_)) => {
            fixed.pop();
            None
        }
        (true, None) | (false, _) => None,
    };
    if fixed.iter().all(TypeDesc::is_any) && rest.as_ref().is_none_or(TypeDesc::is_any) {
        return Ok(None);
    }
    let desc = TypeDesc::Args {
        fixed,
        rest: rest.map(Box::new),
    };
    Ok(Some(ParamContract {
        desc: desc.encode(),
    }))
}
