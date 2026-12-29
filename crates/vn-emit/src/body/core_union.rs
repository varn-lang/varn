use super::context::FnEmitter;
use vn_core::RuntimeKind;
use vn_tir::{BackendTy, DynReason, Elements, Resolution, TirArg, TirExpr, TirExprKind, TyId};

struct Arms {
    core: Vec<(RuntimeKind, BackendTy)>,
    last: BackendTy,
}

impl<'a> FnEmitter<'a> {
    pub(super) fn split_core_union(
        &mut self,
        value: TirExpr,
        ty: BackendTy,
        mut read: impl FnMut(&mut Self, TirExpr) -> TirExpr,
    ) -> Result<TirExpr, TirExpr> {
        let Some(arms) = self.core_union_arms(value.ty) else {
            return Err(value);
        };
        let value = self.pin(value);
        let span = value.span;
        let mut chosen = self.read_arm(value.clone(), arms.last, ty, &mut read);
        for (kind, held) in arms.core.into_iter().rev() {
            let test = TirExpr {
                kind: TirExprKind::KindTest {
                    value: Box::new(value.clone()),
                    kind: vn_core::KindQuery::Exactly(kind),
                },
                ty: BackendTy::Bool,
                res: Resolution::None,
                span,
            };
            chosen = TirExpr {
                kind: TirExprKind::Select {
                    cond: Box::new(test),
                    then_val: Box::new(self.read_arm(value.clone(), held, ty, &mut read)),
                    else_val: Box::new(chosen),
                },
                ty,
                res: Resolution::None,
                span,
            };
        }
        Ok(chosen)
    }

    pub(super) fn pin_arg(&mut self, arg: TirArg) -> TirArg {
        match arg {
            TirArg::Expr(value) => TirArg::Expr(self.pin(value)),
            TirArg::Spread(value) => TirArg::Spread(self.pin(value)),
            TirArg::Named { label, value } => TirArg::Named {
                label,
                value: self.pin(value),
            },
        }
    }

    pub(super) fn is_core_union(&self, ty: BackendTy) -> bool {
        self.union_members(ty)
            .is_some_and(|members| members.iter().any(|member| core_kind(*member).is_some()))
    }

    fn read_arm(
        &mut self,
        value: TirExpr,
        member: BackendTy,
        ty: BackendTy,
        read: &mut impl FnMut(&mut Self, TirExpr) -> TirExpr,
    ) -> TirExpr {
        let mark = self.pending.len();
        let held = self.cast_to(value, member);
        let answer = read(self, held);
        let answer = self.cast_to(answer, ty);
        self.sealed_since(mark, answer)
    }

    fn union_members(&self, ty: BackendTy) -> Option<&[BackendTy]> {
        if let BackendTy::Dynamic(DynReason::Union(id)) = ty.non_nullable(self.tt)
            && self.tt.contains_union(id)
        {
            Some(self.tt.get_union(id))
        } else {
            None
        }
    }

    fn core_union_arms(&mut self, ty: BackendTy) -> Option<Arms> {
        let members = self.union_members(ty)?.to_vec();
        let mut core: Vec<(RuntimeKind, BackendTy)> = Vec::new();
        let mut declared = Vec::new();
        for member in members {
            let member = member.non_nullable(self.tt);
            if matches!(member, BackendTy::Never | BackendTy::Void) {
                continue;
            }
            let Some(kind) = core_kind(member) else {
                declared.push(member);
                continue;
            };
            let member = member.representation();
            match core.iter().position(|(seen, _)| *seen == kind) {
                Some(at) => core[at].1 = self.either_container(core[at].1, member),
                None => core.push((kind, member)),
            }
        }
        let (_, last) = *core.last()?;
        let last = if declared.is_empty() {
            core.pop();
            last
        } else {
            self.either(&declared)
        };
        Some(Arms { core, last })
    }

    fn either(&mut self, members: &[BackendTy]) -> BackendTy {
        match members {
            [only] => *only,
            several => BackendTy::Dynamic(DynReason::Union(self.tt.intern_union(several.to_vec()))),
        }
    }

    fn either_part(&mut self, a: TyId, b: TyId) -> TyId {
        if a == b {
            return a;
        }
        let parts = [self.tt.get(a), self.tt.get(b)];
        let joined = self.either(&parts);
        self.tt.intern(joined)
    }

    fn either_container(&mut self, a: BackendTy, b: BackendTy) -> BackendTy {
        if a == b {
            a
        } else if let (BackendTy::Array(x, _), BackendTy::Array(y, _)) = (a, b) {
            BackendTy::Array(self.either_part(x, y), Elements::Covariant)
        } else if let (BackendTy::Set(x), BackendTy::Set(y)) = (a, b) {
            BackendTy::Set(self.either_part(x, y))
        } else if let (BackendTy::Map(k, v), BackendTy::Map(l, w)) = (a, b) {
            BackendTy::Map(self.either_part(k, l), self.either_part(v, w))
        } else {
            a
        }
    }
}

fn core_kind(ty: BackendTy) -> Option<RuntimeKind> {
    let kind = match ty {
        BackendTy::Literal(_) => return core_kind(ty.representation()),
        BackendTy::Num(kind) => RuntimeKind::storage_of_num(kind),
        BackendTy::Bool => RuntimeKind::Bool,
        BackendTy::Char => RuntimeKind::Char,
        BackendTy::Str => RuntimeKind::Str,
        BackendTy::Bytes => RuntimeKind::Bytes,
        BackendTy::Decimal => RuntimeKind::Decimal,
        BackendTy::BigInt => RuntimeKind::BigInt,
        BackendTy::Array(..) => RuntimeKind::Array,
        BackendTy::Tuple(_) => RuntimeKind::Tuple,
        BackendTy::Map(..) => RuntimeKind::Map,
        BackendTy::Set(_) => RuntimeKind::Set,
        BackendTy::Range(_) => RuntimeKind::Range,
        BackendTy::Task(_) => RuntimeKind::Task,
        BackendTy::TaskHandle(_) => RuntimeKind::TaskHandle,
        BackendTy::GeneratorCursor(_) => RuntimeKind::GeneratorCursor,
        BackendTy::AsyncGeneratorCursor(_) => RuntimeKind::AsyncGeneratorCursor,
        BackendTy::Unique(..)
        | BackendTy::Class(..)
        | BackendTy::Record(_)
        | BackendTy::Enum(..)
        | BackendTy::Fn(_)
        | BackendTy::ClassObject(_)
        | BackendTy::Nullable(_)
        | BackendTy::Void
        | BackendTy::Never
        | BackendTy::Dynamic(_) => return None,
    };
    Some(kind)
}
