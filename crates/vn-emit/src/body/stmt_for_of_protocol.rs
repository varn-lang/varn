use super::context::FnEmitter;
use super::enum_variant::make_variant;
use super::finally_splice;
use super::small_utils::bool_lit;
use super::stmt_for_of::local_var;
use std::sync::Arc;
use vn_core::ast::{Pattern, StmtId};
use vn_core::MemberKey;
use vn_sem::types::Type;
use vn_tir::{
    BackendTy, DynReason, LocalId, Resolution, Span, TirArg, TirExpr, TirExprKind, TirStmt, TirUnOp,
};

pub(super) struct Protocol {
    pub(super) iterator: Option<Type>,
    pub(super) next: Type,
    pub(super) step: Type,
    pub(super) is_await: bool,
}

fn break_if(finished: TirExpr) -> TirStmt {
    TirStmt::If {
        cond: finished,
        then_body: vec![TirStmt::Break],
        else_body: vec![],
    }
}

struct Resumed {
    finished: TirExpr,
    value: TirExpr,
}

struct StepParts {
    finished: TirExpr,
    value: TirExpr,
}

impl FnEmitter<'_> {
    fn protocol_call(
        &mut self,
        it: TirExpr,
        member: MemberKey,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        self.member_call(it, Arc::from(member.name()), vec![], ty, None, None, span)
    }

    fn resume(
        &mut self,
        it: TirExpr,
        element: vn_tir::TyId,
        span: Span,
        out: &mut Vec<TirStmt>,
    ) -> Resumed {
        let element = self.tt.get(element);
        let pulled_ty = BackendTy::Nullable(self.tt.intern(element.non_nullable(self.tt)));
        let pulled_call =
            self.protocol_call(it.clone(), MemberKey::GeneratorResume, pulled_ty, span);
        let pulled = self.fresh_local(pulled_ty);
        out.push(TirStmt::Let {
            local: pulled,
            ty: pulled_ty,
            init: Some(pulled_call),
        });
        let finished = self.protocol_call(it, MemberKey::GeneratorDone, BackendTy::Bool, span);
        let maybe_finished = TirExpr {
            kind: TirExprKind::Unary {
                op: TirUnOp::IsNull,
                operand: Box::new(local_var(pulled, pulled_ty)),
            },
            ty: BackendTy::Bool,
            res: Resolution::None,
            span,
        };
        Resumed {
            finished: TirExpr {
                kind: TirExprKind::Select {
                    cond: Box::new(maybe_finished),
                    then_val: Box::new(finished),
                    else_val: Box::new(bool_lit(false)),
                },
                ty: BackendTy::Bool,
                res: Resolution::None,
                span,
            },
            value: self.cast_to(local_var(pulled, pulled_ty), element),
        }
    }

    pub(super) fn generator_step(
        &mut self,
        it: TirExpr,
        element: vn_tir::TyId,
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        let enum_id = ty.enum_id()?;
        let sum = vn_core::CoreSum::Step;
        let info = self.m.enums.get(enum_id.0 as usize)?;
        let tag = |name: &str| Some(info.variants.iter().find(|v| v.name.as_ref() == name)?.tag);
        let (done, item) = (tag(sum.failure_variant())?, tag(sum.success_variant())?);
        self.m.built_enums.borrow_mut().insert(enum_id.0);

        let mark = self.pending.len();
        let it = self.pin(it);
        let mut stmts = Vec::new();
        let Resumed { finished, value } = self.resume(it, element, span, &mut stmts);
        self.pending.extend(stmts);
        let step = TirExpr {
            kind: TirExprKind::Select {
                cond: Box::new(finished),
                then_val: Box::new(make_variant(enum_id, done, vec![], ty, span)),
                else_val: Box::new(make_variant(
                    enum_id,
                    item,
                    vec![TirArg::Expr(value)],
                    ty,
                    span,
                )),
            },
            ty,
            res: Resolution::None,
            span,
        };
        Some(self.sealed_since(mark, step))
    }

    fn step_parts(&mut self, step: &TirExpr, step_ty: BackendTy) -> StepParts {
        let sum = vn_core::CoreSum::Step;
        let checked = "the checker only plans a protocol loop over a `Step`";
        let enum_id = step_ty
            .enum_id()
            .unwrap_or_else(|| unreachable!("{checked}"));
        let element = match step_ty {
            BackendTy::Enum(_, args) => self.tt.get_list(args).first().copied(),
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
            | BackendTy::ClassObject(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::Task(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => None,
        };
        let info = self
            .m
            .enums
            .get(enum_id.0 as usize)
            .unwrap_or_else(|| unreachable!("{checked}"));
        let variant = |name: &str| {
            info.variants
                .iter()
                .find(|variant| variant.name.as_ref() == name)
                .unwrap_or_else(|| unreachable!("{checked}"))
        };
        let done_tag = variant(sum.failure_variant()).tag;
        let item = variant(sum.success_variant());
        let item_tag = item.tag;
        let payload = item
            .payload
            .first()
            .copied()
            .unwrap_or_else(|| unreachable!("{checked}"));
        let int = |kind| TirExpr {
            kind,
            ty: BackendTy::INT,
            res: Resolution::None,
            span: Span::EMPTY,
        };
        let finished = TirExpr {
            kind: TirExprKind::Binary {
                op: vn_core::BinOp::Eq,
                lhs: Box::new(int(TirExprKind::Discriminant {
                    value: Box::new(step.clone()),
                })),
                rhs: Box::new(int(TirExprKind::IntLit(done_tag))),
            },
            ty: BackendTy::Bool,
            res: Resolution::None,
            span: Span::EMPTY,
        };
        let held = TirExpr {
            kind: TirExprKind::VariantPayload {
                value: Box::new(step.clone()),
                tag: item_tag,
                field: info.fields.len() as u16,
            },
            ty: payload,
            res: Resolution::EnumVariant {
                enum_id,
                tag: item_tag,
            },
            span: Span::EMPTY,
        };
        let value = match element {
            Some(element) => self.cast_to(held, element),
            None => held,
        };
        StepParts { finished, value }
    }

    fn closing_on_exit(
        &mut self,
        it: LocalId,
        it_ty: BackendTy,
        walk: TirStmt,
        awaited_close: Option<BackendTy>,
    ) -> Vec<TirStmt> {
        let dyn_ty = BackendTy::Dynamic(DynReason::Runtime);
        let close_call = self.member_call(
            local_var(it, it_ty),
            Arc::from(MemberKey::IterClose.name()),
            vec![],
            awaited_close.unwrap_or(BackendTy::Void),
            None,
            None,
            Span::EMPTY,
        );
        let close = TirStmt::Expr(if awaited_close.is_some() {
            TirExpr {
                kind: TirExprKind::Await {
                    future: Box::new(close_call),
                },
                ty: BackendTy::Void,
                res: Resolution::None,
                span: Span::EMPTY,
            }
        } else {
            close_call
        });
        let fin = vec![close];
        let caught = self.fresh_local(dyn_ty);
        let rethrow = TirStmt::Throw(local_var(caught, dyn_ty));
        let body = finally_splice::splice_finally_before_exits(vec![walk], &fin, &mut |ty| {
            self.fresh_local(ty)
        });
        let catch_body =
            finally_splice::splice_finally_before_exits_and_throw(vec![rethrow], &fin, &mut |ty| {
                self.fresh_local(ty)
            });
        let mut out = vec![TirStmt::Try {
            body,
            catch_local: caught,
            catch_body,
        }];
        out.extend(fin);
        out
    }

    pub(super) fn for_of_protocol(
        &mut self,
        left: &Pattern,
        source: TirExpr,
        plan: &Protocol,
        body: StmtId,
    ) -> Vec<TirStmt> {
        let mut out = Vec::new();
        let step_ty = self.lower_checked(&plan.step);
        let iterator = match &plan.iterator {
            Some(ty) => {
                let ty = self.lower_checked(ty);
                self.member_call(
                    source,
                    Arc::from(MemberKey::Iter.name()),
                    vec![],
                    ty,
                    None,
                    None,
                    Span::EMPTY,
                )
            }
            None => source,
        };
        let it_ty = iterator.ty;
        let it = self.fresh_local(it_ty);
        out.push(TirStmt::Let {
            local: it,
            ty: it_ty,
            init: Some(iterator),
        });
        out.extend(std::mem::take(&mut self.pending));

        let next_ty = self.lower_checked(&plan.next);
        let mut loop_body = std::mem::take(&mut self.pending);
        let value = match it_ty {
            BackendTy::GeneratorCursor(element) => {
                let Resumed { finished, value } =
                    self.resume(local_var(it, it_ty), element, Span::EMPTY, &mut loop_body);
                loop_body.push(break_if(finished));
                value
            }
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
            | BackendTy::ClassObject(_)
            | BackendTy::Enum(..)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::Task(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => {
                let mut next_call = self.protocol_call(
                    local_var(it, it_ty),
                    MemberKey::IterNext,
                    next_ty,
                    Span::EMPTY,
                );
                if plan.is_await {
                    next_call = TirExpr {
                        kind: TirExprKind::Await {
                            future: Box::new(next_call),
                        },
                        ty: step_ty,
                        res: Resolution::None,
                        span: Span::EMPTY,
                    };
                }
                let step = self.fresh_local(step_ty);
                let StepParts { finished, value } =
                    self.step_parts(&local_var(step, step_ty), step_ty);
                loop_body.append(&mut self.pending);
                loop_body.push(TirStmt::Let {
                    local: step,
                    ty: step_ty,
                    init: Some(next_call),
                });
                loop_body.push(break_if(finished));
                value
            }
        };
        self.bind_pattern(left, value, &mut loop_body);
        loop_body.extend(self.lower_stmt_as_block(body));
        let walk = TirStmt::Loop {
            cond: bool_lit(true),
            body: loop_body,
        };
        if !matches!(
            it_ty,
            BackendTy::GeneratorCursor(_) | BackendTy::AsyncGeneratorCursor(_)
        ) {
            out.push(walk);
            return out;
        }
        let awaited_close =
            matches!(next_ty, BackendTy::Task(_) | BackendTy::TaskHandle(_)).then_some(next_ty);
        out.extend(self.closing_on_exit(it, it_ty, walk, awaited_close));
        out
    }
}
