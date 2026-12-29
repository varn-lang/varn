use crate::ty::BackendTy;
use crate::Signature;
use crate::TirModule;

pub(super) fn assignable(m: &TirModule, from: BackendTy, to: BackendTy) -> bool {
    assignable_with_depth(m, from, to, 0)
}

const ASSIGNABLE_DEPTH_LIMIT: usize = 32;

fn assignable_with_depth(m: &TirModule, from: BackendTy, to: BackendTy, depth: usize) -> bool {
    if depth > ASSIGNABLE_DEPTH_LIMIT {
        return true;
    }

    if matches!(from, BackendTy::Dynamic(_)) || matches!(to, BackendTy::Dynamic(_)) {
        return true;
    }
    if from == to {
        return true;
    }

    if matches!(from, BackendTy::Literal(_)) && !matches!(to, BackendTy::Literal(_)) {
        return assignable_with_depth(m, from.representation(), to, depth + 1);
    }

    if from == BackendTy::Never {
        return true;
    }

    if let (BackendTy::Record(a), BackendTy::Record(b)) = (from, to) {
        let (a, b) = (m.types.get_shape(a), m.types.get_shape(b));
        return a.len() == b.len()
            && a.iter().all(|given| {
                b.iter().any(|taken| {
                    taken.name == given.name
                        && assignable_with_depth(m, given.ty, taken.ty, depth + 1)
                })
            });
    }

    if from == BackendTy::INT
        && matches!(
            to,
            BackendTy::FLOAT | BackendTy::Decimal | BackendTy::BigInt
        )
    {
        return true;
    }

    if let (BackendTy::Array(a, _), BackendTy::Array(b, _))
    | (BackendTy::Set(a), BackendTy::Set(b))
    | (BackendTy::Range(a), BackendTy::Range(b))
    | (BackendTy::TaskHandle(a), BackendTy::TaskHandle(b))
    | (BackendTy::TaskHandle(a) | BackendTy::Task(a), BackendTy::Task(b))
    | (BackendTy::ClassObject(a), BackendTy::ClassObject(b))
    | (BackendTy::GeneratorCursor(a), BackendTy::GeneratorCursor(b))
    | (BackendTy::AsyncGeneratorCursor(a), BackendTy::AsyncGeneratorCursor(b)) = (from, to)
        && m.types.contains(a)
        && m.types.contains(b)
    {
        return assignable_with_depth(m, m.types.get(a), m.types.get(b), depth + 1);
    }
    if let (BackendTy::Map(ak, av), BackendTy::Map(bk, bv)) = (from, to)
        && m.types.contains(ak)
        && m.types.contains(av)
        && m.types.contains(bk)
        && m.types.contains(bv)
    {
        return assignable_with_depth(m, m.types.get(ak), m.types.get(bk), depth + 1)
            && assignable_with_depth(m, m.types.get(av), m.types.get(bv), depth + 1);
    }
    if let (BackendTy::Tuple(a), BackendTy::Tuple(b)) = (from, to)
        && m.types.contains_list(a)
        && m.types.contains_list(b)
    {
        let fa = m.types.get_list(a).to_vec();
        let fb = m.types.get_list(b).to_vec();
        if fa.len() != fb.len() {
            return false;
        }
        return fa
            .into_iter()
            .zip(fb)
            .all(|(x, y)| assignable_with_depth(m, x, y, depth + 1));
    }

    if let (BackendTy::Class(sub, _), BackendTy::Class(sup, _)) = (from, to) {
        let mut cur = Some(sub);
        let mut hops = 0;
        while let Some(c) = cur {
            if c == sup {
                return true;
            }
            if hops > ASSIGNABLE_DEPTH_LIMIT {
                break;
            }
            hops += 1;
            cur = m.class(c).and_then(|ci| ci.parent);
        }
    }
    if let (BackendTy::Enum(given, _), BackendTy::Enum(taken, _)) = (from, to)
        && given == taken
    {
        return true;
    }
    if let (BackendTy::Nullable(fi), BackendTy::Nullable(ti)) = (from, to) {
        if !m.types.contains(fi) || !m.types.contains(ti) {
            return true;
        }
        return assignable_with_depth(m, m.types.get(fi), m.types.get(ti), depth + 1);
    }

    if let (BackendTy::Fn(source), BackendTy::Fn(target)) = (from, to)
        && let (Some(source), Some(target)) = (m.signature(source), m.signature(target))
    {
        return function_assignable(m, source, target, depth + 1);
    }

    if let BackendTy::Nullable(inner) = to {
        if !m.types.contains(inner) {
            return true;
        }
        return assignable_with_depth(m, from, m.types.get(inner), depth + 1);
    }
    false
}

fn function_assignable(
    m: &TirModule,
    source: &Signature,
    target: &Signature,
    depth: usize,
) -> bool {
    let fixed = |signature: &Signature| signature.params.len() - usize::from(signature.has_rest);
    let omissible = |ty: &BackendTy| matches!(ty, BackendTy::Nullable(_) | BackendTy::Dynamic(_));
    if !target.has_rest
        && !source.params[target.params.len().min(fixed(source))..fixed(source)]
            .iter()
            .all(omissible)
    {
        return false;
    }
    let shared = fixed(source).min(fixed(target));
    let params_accept = source.params[..shared]
        .iter()
        .zip(&target.params[..shared])
        .all(|(taken, given)| assignable_with_depth(m, *given, *taken, depth));
    params_accept
        && (target.return_ty == BackendTy::Void
            || assignable_with_depth(m, source.return_ty, target.return_ty, depth))
}
