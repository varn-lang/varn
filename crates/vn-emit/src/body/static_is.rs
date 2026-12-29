use super::context::FnEmitter;
use super::expr_special::bool_lit_at;
use vn_core::{KindQuery, ValueForm};
use vn_tir::{BackendTy, DynReason, Resolution, Span, TirExpr, TirExprKind, TyListId};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Belongs {
    Always,
    Never,
    Undecided,
}

impl<'a> FnEmitter<'a> {
    pub(super) fn decided_by_its_type(
        &self,
        value: &TirExpr,
        target: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        let (mut inside, mut outside) = (Vec::new(), Vec::new());
        for member in self.alternatives(value.ty)? {
            match self.belongs(member, target) {
                Belongs::Always => inside.push(member),
                Belongs::Never => outside.push(member),
                Belongs::Undecided => return None,
            }
        }
        if outside.is_empty() && inside.is_empty() {
            return None;
        }
        if outside.is_empty() || inside.is_empty() {
            return Some(bool_lit_at(outside.is_empty(), span));
        }
        let inside = self.forms(&inside);
        let outside = self.forms(&outside);
        let apart = |(a, b): (&Option<ValueForm>, &Option<ValueForm>)| a.is_some() && a != b;
        let disjoint = inside
            .iter()
            .all(|a| outside.iter().all(|b| apart((a, b)) || apart((b, a))));
        if !disjoint {
            return None;
        }
        let by_presence = testable(&inside);
        let by_absence = testable(&outside);
        match (by_presence, by_absence) {
            (Some(forms), Some(others)) if cost(&forms) <= cost(&others) => {
                Some(has_any(value, &forms, span))
            }
            (Some(forms), None) => Some(has_any(value, &forms, span)),
            (Some(_) | None, Some(others)) => Some(negated(has_any(value, &others, span))),
            (None, None) => None,
        }
    }

    fn alternatives(&self, ty: BackendTy) -> Option<Vec<BackendTy>> {
        match ty {
            BackendTy::Nullable(inner) => {
                let mut members = self.alternatives(self.tt.get(inner))?;
                members.push(BackendTy::Void);
                Some(members)
            }
            BackendTy::Dynamic(DynReason::Union(id)) if self.tt.contains_union(id) => {
                let mut members = Vec::new();
                for member in self.tt.get_union(id) {
                    members.extend(self.alternatives(*member)?);
                }
                Some(members)
            }
            BackendTy::Dynamic(_)
            | BackendTy::Record(_)
            | BackendTy::ClassObject(_)
            | BackendTy::Void => None,
            BackendTy::Never => Some(Vec::new()),
            BackendTy::Literal(_)
            | BackendTy::Unique(..)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Array(..)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::Task(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(..)
            | BackendTy::Enum(..)
            | BackendTy::Fn(_) => Some(vec![ty]),
        }
    }

    fn belongs(&self, member: BackendTy, target: BackendTy) -> Belongs {
        let Some(targets) = self.alternatives(target) else {
            return Belongs::Undecided;
        };
        let mut answer = Belongs::Never;
        for target in targets {
            match self.belongs_to_one(member, target) {
                Belongs::Always => return Belongs::Always,
                Belongs::Undecided => answer = Belongs::Undecided,
                Belongs::Never => {}
            }
        }
        answer
    }

    fn belongs_to_one(&self, member: BackendTy, target: BackendTy) -> Belongs {
        if member == target {
            return if self.names_one_type(member) {
                Belongs::Always
            } else {
                Belongs::Undecided
            };
        }
        if let (BackendTy::Class(held, _), BackendTy::Class(wanted, TyListId::NONE)) =
            (member, target)
        {
            return if self.descends(held, wanted) {
                Belongs::Always
            } else {
                Belongs::Undecided
            };
        }
        if let (BackendTy::Num(_), BackendTy::Num(_)) = (member, target) {
            return Belongs::Never;
        }
        if let (BackendTy::Literal(_), BackendTy::Literal(_)) = (member, target) {
            return Belongs::Undecided;
        }
        if let BackendTy::Literal(_) = member
            && member.representation() == target
        {
            return Belongs::Always;
        }
        match (self.form(member), self.form(target)) {
            (Some(held), Some(wanted)) if held != wanted => Belongs::Never,
            (Some(_) | None, Some(_) | None) => Belongs::Undecided,
        }
    }

    fn descends(&self, class: vn_tir::ClassId, ancestor: vn_tir::ClassId) -> bool {
        let mut current = Some(class);
        while let Some(at) = current {
            if at == ancestor {
                return true;
            }
            current = self
                .m
                .classes
                .get(at.0 as usize)
                .and_then(|info| info.parent);
        }
        false
    }

    fn names_one_type(&self, ty: BackendTy) -> bool {
        let one = |id| self.names_one_type(self.tt.get(id));
        let every = |list| {
            self.tt
                .get_list(list)
                .iter()
                .all(|ty| self.holds_one_type(*ty))
        };
        match ty {
            BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Literal(_)
            | BackendTy::Void
            | BackendTy::Unique(..) => true,
            BackendTy::Class(_, args) | BackendTy::Enum(_, args) => {
                args == TyListId::NONE || every(args)
            }
            BackendTy::Array(element, _) | BackendTy::Set(element) => {
                one(element) && self.holds_one_type(self.tt.get(element))
            }
            BackendTy::Map(key, value) => {
                one(key)
                    && one(value)
                    && self.holds_one_type(self.tt.get(key))
                    && self.holds_one_type(self.tt.get(value))
            }
            BackendTy::Range(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::Task(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::ClassObject(_)
            | BackendTy::Tuple(_)
            | BackendTy::Record(_)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Never
            | BackendTy::Dynamic(_) => false,
        }
    }

    fn holds_one_type(&self, ty: BackendTy) -> bool {
        if let BackendTy::Class(..) | BackendTy::Literal(_) = ty {
            false
        } else {
            self.names_one_type(ty)
        }
    }

    fn forms(&self, members: &[BackendTy]) -> Vec<Option<ValueForm>> {
        let mut forms: Vec<Option<ValueForm>> = Vec::new();
        for member in members {
            let form = self.form(*member);
            if !forms.contains(&form) {
                forms.push(form);
            }
        }
        forms
    }

    fn form(&self, ty: BackendTy) -> Option<ValueForm> {
        use vn_core::{FloatKind, IntKind, NumKind};
        Some(match ty {
            BackendTy::Literal(_) | BackendTy::Unique(..) => return self.form(ty.representation()),
            BackendTy::Void => ValueForm::Null,
            BackendTy::Num(NumKind::Int(IntKind::U64)) => ValueForm::U64,
            BackendTy::Num(NumKind::Int(_)) => ValueForm::Int,
            BackendTy::Num(NumKind::Float(FloatKind::F32)) => ValueForm::F32,
            BackendTy::Num(NumKind::Float(FloatKind::F64)) => ValueForm::Float,
            BackendTy::Bool => ValueForm::Bool,
            BackendTy::Char => ValueForm::Char,
            BackendTy::Str => ValueForm::Text,
            BackendTy::Bytes => ValueForm::Bytes,
            BackendTy::Decimal => ValueForm::Decimal,
            BackendTy::BigInt => ValueForm::BigInt,
            BackendTy::Array(..) => ValueForm::Array,
            BackendTy::Map(..) => ValueForm::Map,
            BackendTy::Set(_) => ValueForm::Set,
            BackendTy::Class(..) => ValueForm::Instance,
            BackendTy::Enum(id, _) if self.tt.is_plain_enum(id) => ValueForm::PlainEnum,
            BackendTy::Enum(..) => ValueForm::EnumCell,
            BackendTy::Range(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::Task(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::ClassObject(_)
            | BackendTy::Tuple(_)
            | BackendTy::Record(_)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Never
            | BackendTy::Dynamic(_) => return None,
        })
    }
}

fn testable(forms: &[Option<ValueForm>]) -> Option<Vec<ValueForm>> {
    forms.iter().copied().collect()
}

fn cost(forms: &[ValueForm]) -> usize {
    forms
        .iter()
        .map(|form| if form.is_inline() { 1 } else { 4 })
        .sum()
}

fn has_any(value: &TirExpr, forms: &[ValueForm], span: Span) -> TirExpr {
    let mut any: Option<TirExpr> = None;
    for form in forms {
        let test = logical(
            TirExprKind::KindTest {
                value: Box::new(value.clone()),
                kind: KindQuery::Form(*form),
            },
            span,
        );
        any = Some(match any {
            None => test,
            Some(earlier) => logical(
                TirExprKind::Select {
                    cond: Box::new(earlier),
                    then_val: Box::new(bool_lit_at(true, span)),
                    else_val: Box::new(test),
                },
                span,
            ),
        });
    }
    any.unwrap_or_else(|| bool_lit_at(false, span))
}

fn negated(test: TirExpr) -> TirExpr {
    let span = test.span;
    logical(
        TirExprKind::Unary {
            op: vn_tir::TirUnOp::Scalar(vn_core::UnOp::Not),
            operand: Box::new(test),
        },
        span,
    )
}

fn logical(kind: TirExprKind, span: Span) -> TirExpr {
    TirExpr {
        kind,
        ty: BackendTy::Bool,
        res: Resolution::None,
        span,
    }
}
