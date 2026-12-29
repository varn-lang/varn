use super::context::FnEmitter;
use super::small_utils::{bool_lit, int_lit};
use std::sync::Arc;
use vn_core::ast::{ExprId, ExprKind, Pattern, StmtId};
use vn_core::char_step::{STEP_CODE_SHIFT, STEP_END, STEP_WIDTH_MASK};
use vn_core::runtime_ops::RuntimeOp;
use vn_core::BinOp;
use vn_core::MemberKey;
use vn_sem::output::ForOfPlan;
use vn_tir::{BackendTy, LocalId, Resolution, Span, TirArg, TirExpr, TirExprKind, TirStmt};

pub(super) fn local_var(local: vn_tir::LocalId, ty: BackendTy) -> TirExpr {
    TirExpr {
        kind: TirExprKind::Var,
        ty,
        res: Resolution::Local(local),
        span: Span::EMPTY,
    }
}

pub(super) fn binary(op: BinOp, lhs: TirExpr, rhs: TirExpr, ty: BackendTy) -> TirExpr {
    TirExpr {
        kind: TirExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        ty,
        res: Resolution::None,
        span: Span::EMPTY,
    }
}

pub(super) fn assign(target: TirExpr, value: TirExpr) -> TirStmt {
    TirStmt::Expr(TirExpr {
        kind: TirExprKind::Assign {
            target: Box::new(target),
            value: Box::new(value),
        },
        ty: BackendTy::Void,
        res: Resolution::None,
        span: Span::EMPTY,
    })
}

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_for_of(
        &mut self,
        left: &Pattern,
        right: ExprId,
        body: StmtId,
        is_await: bool,
    ) -> Vec<TirStmt> {
        if is_await && self.top_level {
            self.saw_await = true;
        }
        if !is_await
            && let ExprKind::Range {
                start,
                end,
                inclusive,
            } = &self.ast_arena.expr(right).kind
            && matches!(self.expr_ty(*start).representation(), BackendTy::INT)
            && matches!(self.expr_ty(*end).representation(), BackendTy::INT)
        {
            let (start, end, inclusive) = (*start, *end, *inclusive);
            let lo = self.lower_expr(start);
            let hi = self.lower_expr(end);
            return self.range_loop(left, lo, hi, inclusive, body);
        }

        let plan = self.m.desugar.for_of_plans.get(&right.index()).copied();
        let source = self.lower_expr(right);
        let mut out = std::mem::take(&mut self.pending);
        match plan {
            Some(ForOfPlan::Collection { method, elem }) => {
                let elem = self.lower_checked(&elem);
                let items = match method {
                    None => source,
                    Some(key) => self.snapshot(source, key, elem),
                };
                let items = self.hoist(items);
                out.extend(std::mem::take(&mut self.pending));
                out.extend(self.for_of_over_array(left, items, elem, body));
            }
            Some(ForOfPlan::Entries { key, value, entry }) => {
                let map = self.hoist(source);
                out.extend(std::mem::take(&mut self.pending));
                let key = self.lower_checked(&key);
                let value = self.lower_checked(&value);
                let entry = self.lower_checked(&entry);
                out.extend(self.for_of_entries(left, map, (key, value), entry, body));
            }
            Some(ForOfPlan::Text) => {
                let text = self.hoist(source);
                out.extend(std::mem::take(&mut self.pending));
                out.extend(self.for_of_text(left, text, body));
            }
            Some(ForOfPlan::IntRange) => {
                let range = self.hoist(source);
                out.extend(std::mem::take(&mut self.pending));
                let field = |me: &mut Self, key: MemberKey| {
                    me.field_access(
                        range.clone(),
                        Arc::from(key.name()),
                        BackendTy::INT,
                        Span::EMPTY,
                    )
                };
                let start = field(self, MemberKey::Start);
                let count = field(self, MemberKey::Length);
                let stride = field(self, MemberKey::Stride);
                let start = self.hoist(start);
                let stride = self.hoist(stride);
                out.extend(std::mem::take(&mut self.pending));
                out.extend(self.int_loop(left, int_lit(0), count, body, move |i| {
                    let offset = binary(BinOp::Mul, i, stride, BackendTy::INT);
                    binary(BinOp::Add, start, offset, BackendTy::INT)
                }));
            }
            Some(ForOfPlan::Protocol {
                iterator,
                next,
                step,
            }) => {
                let plan = super::stmt_for_of_protocol::Protocol {
                    iterator,
                    next,
                    step,
                    is_await,
                };
                out.extend(self.for_of_protocol(left, source, &plan, body));
            }
            None => {}
        }
        out
    }

    pub(super) fn lower_checked(&mut self, ty: &vn_sem::types::Type) -> BackendTy {
        crate::ty::lower_type(
            ty,
            self.m.checker_table,
            self.m.interner,
            self.tt,
            self.m.names,
        )
    }

    /// `for (x in lo..hi)` / `for (x in lo..=hi)` as a counted loop that never
    /// computes a value outside `int`: no `lo - 1` before the first step and no
    /// `hi + 1` for an inclusive end, so `int.MIN_VALUE..` and `..=int.MAX_VALUE`
    /// iterate like any other range.
    fn range_loop(
        &mut self,
        left: &Pattern,
        lo: TirExpr,
        hi: TirExpr,
        inclusive: bool,
        body: StmtId,
    ) -> Vec<TirStmt> {
        let mut out = std::mem::take(&mut self.pending);
        let lo = self.hoist(lo);
        let hi = self.hoist(hi);
        out.extend(std::mem::take(&mut self.pending));
        let next = self.fresh_local(BackendTy::INT);
        out.push(TirStmt::Let {
            local: next,
            ty: BackendTy::INT,
            init: Some(lo),
        });
        let i = self.fresh_local(BackendTy::INT);
        out.push(TirStmt::Let {
            local: i,
            ty: BackendTy::INT,
            init: Some(int_lit(0)),
        });
        let var = |local| local_var(local, BackendTy::INT);
        let successor = binary(BinOp::Add, var(i), int_lit(1), BackendTy::INT);
        let mut loop_body = Vec::new();
        if inclusive {
            let done = self.fresh_local(BackendTy::Bool);
            out.push(TirStmt::Let {
                local: done,
                ty: BackendTy::Bool,
                init: Some(bool_lit(false)),
            });
            loop_body.push(TirStmt::If {
                cond: local_var(done, BackendTy::Bool),
                then_body: vec![TirStmt::Break],
                else_body: vec![],
            });
            loop_body.push(TirStmt::If {
                cond: binary(BinOp::Le, var(next), hi.clone(), BackendTy::Bool),
                then_body: vec![],
                else_body: vec![TirStmt::Break],
            });
            loop_body.push(assign(var(i), var(next)));
            loop_body.push(TirStmt::If {
                cond: binary(BinOp::Lt, var(i), hi, BackendTy::Bool),
                then_body: vec![assign(var(next), successor)],
                else_body: vec![assign(local_var(done, BackendTy::Bool), bool_lit(true))],
            });
        } else {
            loop_body.push(TirStmt::If {
                cond: binary(BinOp::Lt, var(next), hi, BackendTy::Bool),
                then_body: vec![],
                else_body: vec![TirStmt::Break],
            });
            loop_body.push(assign(var(i), var(next)));
            loop_body.push(assign(var(next), successor));
        }
        self.bind_pattern(left, var(i), &mut loop_body);
        loop_body.extend(self.lower_stmt_as_block(body));
        out.push(TirStmt::Loop {
            cond: bool_lit(true),
            body: loop_body,
        });
        out
    }

    fn int_loop(
        &mut self,
        left: &Pattern,
        lo: TirExpr,
        hi: TirExpr,
        body: StmtId,
        element: impl FnOnce(TirExpr) -> TirExpr,
    ) -> Vec<TirStmt> {
        let mut out = Vec::new();
        let hi = self.hoist(hi);
        out.extend(std::mem::take(&mut self.pending));
        let i = self.fresh_local(BackendTy::INT);
        out.push(TirStmt::Let {
            local: i,
            ty: BackendTy::INT,
            init: Some(binary(BinOp::Sub, lo, int_lit(1), BackendTy::INT)),
        });
        let ivar = || local_var(i, BackendTy::INT);
        let mut loop_body = vec![
            assign(
                ivar(),
                binary(BinOp::Add, ivar(), int_lit(1), BackendTy::INT),
            ),
            TirStmt::If {
                cond: binary(BinOp::Lt, ivar(), hi, BackendTy::Bool),
                then_body: vec![],
                else_body: vec![TirStmt::Break],
            },
        ];
        self.bind_pattern(left, element(ivar()), &mut loop_body);
        loop_body.extend(self.lower_stmt_as_block(body));
        out.push(TirStmt::Loop {
            cond: bool_lit(true),
            body: loop_body,
        });
        out
    }

    fn snapshot(&mut self, collection: TirExpr, of: MemberKey, elem: BackendTy) -> TirExpr {
        let ty = BackendTy::Array(self.tt.intern(elem), vn_tir::Elements::Covariant);
        self.member_call(
            collection,
            Arc::from(of.name()),
            vec![],
            ty,
            None,
            None,
            Span::EMPTY,
        )
    }

    fn for_of_text(&mut self, left: &Pattern, text: TirExpr, body: StmtId) -> Vec<TirStmt> {
        let op = |op: RuntimeOp, subject: TirExpr, args: Vec<TirArg>, ty: BackendTy| TirExpr {
            kind: TirExprKind::MethodCall {
                recv: Box::new(subject),
                name: Arc::from(op.name()),
                args,
            },
            ty,
            res: Resolution::NativeOp(op.id()),
            span: Span::EMPTY,
        };
        let int_op =
            |op: BinOp, lhs: TirExpr, rhs: i64| binary(op, lhs, int_lit(rhs), BackendTy::INT);
        let int_let = |local: LocalId, init: TirExpr| TirStmt::Let {
            local,
            ty: BackendTy::INT,
            init: Some(init),
        };
        let offset = self.fresh_local(BackendTy::INT);
        let step = self.fresh_local(BackendTy::INT);
        let offset_var = || local_var(offset, BackendTy::INT);
        let step_var = || local_var(step, BackendTy::INT);
        let read = op(
            RuntimeOp::StrStep,
            text,
            vec![TirArg::Expr(offset_var())],
            BackendTy::INT,
        );
        let width = int_op(BinOp::BitAnd, step_var(), STEP_WIDTH_MASK);
        let code = int_op(BinOp::Shr, step_var(), i64::from(STEP_CODE_SHIFT));
        let mut loop_body = vec![
            int_let(step, read),
            TirStmt::If {
                cond: binary(BinOp::Eq, step_var(), int_lit(STEP_END), BackendTy::Bool),
                then_body: vec![TirStmt::Break],
                else_body: vec![],
            },
            assign(
                offset_var(),
                binary(BinOp::Add, offset_var(), width, BackendTy::INT),
            ),
        ];
        let letter = op(RuntimeOp::CharOf, code, Vec::new(), BackendTy::Char);
        self.bind_pattern(left, letter, &mut loop_body);
        loop_body.extend(self.lower_stmt_as_block(body));
        vec![
            int_let(offset, int_lit(0)),
            TirStmt::Loop {
                cond: bool_lit(true),
                body: loop_body,
            },
        ]
    }

    fn for_of_entries(
        &mut self,
        left: &Pattern,
        map: TirExpr,
        (key, value): (BackendTy, BackendTy),
        entry: BackendTy,
        body: StmtId,
    ) -> Vec<TirStmt> {
        let parts = self.entry_parts(left);
        let reads_key = parts.as_ref().is_none_or(|parts| parts[0].is_some());
        let reads_value = !reads_key || parts.as_ref().is_none_or(|parts| parts[1].is_some());
        let mut out = Vec::new();
        let mut column = |me: &mut Self, wanted: bool, of: MemberKey, elem: BackendTy| {
            let items = wanted.then(|| {
                let items = me.snapshot(map.clone(), of, elem);
                me.hoist(items)
            });
            out.extend(std::mem::take(&mut me.pending));
            items
        };
        let keys = column(self, reads_key, MemberKey::Keys, key);
        let values = column(self, reads_value, MemberKey::Values, value);
        let Some(sized) = keys.clone().or_else(|| values.clone()) else {
            unreachable!("an entry loop reads at least one column")
        };
        out.extend(self.indexed_loop(sized, body, |me, at, loop_body| {
            let key = keys.map(|keys| index(keys, at.clone(), key));
            let value = values.map(|values| index(values, at, value));
            match parts {
                Some(parts) => {
                    for (part, read) in parts.into_iter().zip([key, value]) {
                        if let (Some(part), Some(read)) = (part, read) {
                            me.bind_pattern(part, read, loop_body);
                        }
                    }
                }
                None => {
                    let pair = TirExpr {
                        kind: TirExprKind::TupleLit(key.into_iter().chain(value).collect()),
                        ty: entry,
                        res: Resolution::None,
                        span: Span::EMPTY,
                    };
                    me.bind_pattern(left, pair, loop_body);
                }
            }
        }));
        out
    }

    fn entry_parts<'p>(&self, left: &'p Pattern) -> Option<[Option<&'p Pattern>; 2]> {
        let Pattern::Array {
            elements,
            rest: None,
            ..
        } = left
        else {
            return None;
        };
        if elements.len() > 2 {
            return None;
        }
        let part = |at: usize| {
            let slot = elements.get(at)?.as_ref()?;
            (!self.is_placeholder(&slot.pattern)).then_some(&slot.pattern)
        };
        Some([part(0), part(1)])
    }

    pub(super) fn for_of_over_array(
        &mut self,
        left: &Pattern,
        arr: TirExpr,
        elem_ty: BackendTy,
        body: StmtId,
    ) -> Vec<TirStmt> {
        let source = arr.clone();
        self.indexed_loop(arr, body, |me, at, loop_body| {
            me.bind_pattern(left, index(source, at, elem_ty), loop_body);
        })
    }

    fn indexed_loop(
        &mut self,
        sized: TirExpr,
        body: StmtId,
        bind: impl FnOnce(&mut Self, TirExpr, &mut Vec<TirStmt>),
    ) -> Vec<TirStmt> {
        let mut out = Vec::new();
        let idx = self.fresh_local(BackendTy::INT);
        out.push(TirStmt::Let {
            local: idx,
            ty: BackendTy::INT,
            init: Some(int_lit(-1)),
        });
        let idx_var = || local_var(idx, BackendTy::INT);
        let len = self.field_access(
            sized,
            Arc::from(MemberKey::Length.name()),
            BackendTy::INT,
            Span::EMPTY,
        );
        let mut loop_body = vec![
            assign(
                idx_var(),
                binary(BinOp::Add, idx_var(), int_lit(1), BackendTy::INT),
            ),
            TirStmt::If {
                cond: binary(BinOp::Lt, idx_var(), len, BackendTy::Bool),
                then_body: vec![],
                else_body: vec![TirStmt::Break],
            },
        ];
        bind(self, idx_var(), &mut loop_body);
        loop_body.extend(self.lower_stmt_as_block(body));
        out.push(TirStmt::Loop {
            cond: bool_lit(true),
            body: loop_body,
        });
        out
    }
}

fn index(object: TirExpr, at: TirExpr, ty: BackendTy) -> TirExpr {
    TirExpr {
        kind: TirExprKind::Index {
            object: Box::new(object),
            index: Box::new(at),
        },
        ty,
        res: Resolution::None,
        span: Span::EMPTY,
    }
}
