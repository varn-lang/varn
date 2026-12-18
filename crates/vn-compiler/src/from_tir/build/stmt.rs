use super::context::{Builder, LoopCtx, Result};
use crate::ssa::ir::{SsaVar, Terminator};
use crate::OptError;
use vn_tir::TirStmt;
use vn_tir::{BackendTy, DynReason};
use vn_types::ssa::SsaOp;

pub(super) fn stmt_offset(s: &TirStmt) -> Option<u32> {
    match s {
        TirStmt::Expr(e) => first_real_span(e),
        TirStmt::Let { init: Some(e), .. } => first_real_span(e),
        TirStmt::Return(Some(e)) => first_real_span(e),
        TirStmt::Throw(e) => first_real_span(e),
        TirStmt::NoMatch(span) => (span.end > 0).then_some(span.start),
        TirStmt::If { cond, .. } => first_real_span(cond),
        TirStmt::Loop { cond, .. } => first_real_span(cond),
        TirStmt::Try { body, .. } => body.first().and_then(stmt_offset),
        TirStmt::Let { .. }
        | TirStmt::Return(None)
        | TirStmt::Break
        | TirStmt::Continue
        | TirStmt::BuildClass(_) => None,
    }
}

fn first_real_span(e: &vn_tir::TirExpr) -> Option<u32> {
    if e.span.end > 0 {
        return Some(e.span.start);
    }
    vn_tir::children::child_exprs(e)
        .into_iter()
        .find_map(first_real_span)
}

impl<'m> Builder<'m> {
    pub(super) fn lower_block(&mut self, stmts: &[TirStmt]) -> Result<()> {
        for (i, s) in stmts.iter().enumerate() {
            if !self.is_open() {
                break;
            }
            self.lower_stmt(s)?;
            self.note_closure_binding(&stmts[i + 1..], s);
        }
        Ok(())
    }

    pub(super) fn lower_seq(
        &mut self,
        stmts: &[TirStmt],
        value: &vn_tir::TirExpr,
    ) -> Result<crate::ssa::ir::Value> {
        self.lower_block(stmts)?;
        if !self.is_open() {
            let dead = self.new_block();
            self.seal_block(dead);
            self.current = dead;
        }
        self.lower_expr(value)
    }

    pub(super) fn lower_stmt(&mut self, s: &TirStmt) -> Result<()> {
        if let Some(offset) = stmt_offset(s) {
            self.set_line_at(offset);
        }
        match s {
            TirStmt::Expr(e) => {
                self.lower_expr(e)?;
                if e.ty == vn_tir::BackendTy::Never {
                    self.set_term(Terminator::Unreachable);
                }
            }
            TirStmt::Let { local, ty, init } => {
                let declared = *ty;
                let var = self.local_var(local.0);
                self.var_ty.insert(var, declared);
                let value = match init {
                    Some(e) => {
                        let v = self.lower_expr(e)?;
                        let v = self.widen_for(v, e.ty, declared);
                        self.coerce(v, declared)
                    }
                    None => match declared {
                        BackendTy::Unique(..) | BackendTy::Literal(_) => {
                            self.zero_value(declared.representation())
                        }
                        BackendTy::Num(vn_core::NumKind::Int(_)) => self.int_literal(0, declared),
                        BackendTy::Num(vn_core::NumKind::Float(_)) => {
                            self.emit(SsaOp::ConstFloat(0.0), declared)
                        }
                        BackendTy::Bool => self.emit(SsaOp::ConstBool(false), declared),
                        BackendTy::Str
                        | BackendTy::Char
                        | BackendTy::Bytes
                        | BackendTy::Enum(..)
                        | BackendTy::Fn(_)
                        | BackendTy::Dynamic(_)
                        | BackendTy::Decimal
                        | BackendTy::BigInt
                        | BackendTy::Void
                        | BackendTy::Never
                        | BackendTy::Array(_)
                        | BackendTy::Map(..)
                        | BackendTy::Set(_)
                        | BackendTy::Range(_)
                        | BackendTy::Task(_)
                        | BackendTy::Generator(_)
                        | BackendTy::AsyncGenerator(_)
                        | BackendTy::ClassObject(_)
                        | BackendTy::TaskHandle(_)
                        | BackendTy::Tuple(_)
                        | BackendTy::Class(..)
                        | BackendTy::Record(_)
                        | BackendTy::Nullable(_) => self.emit(SsaOp::ConstNull, declared),
                    },
                };
                self.store_var(var, value);
                if init
                    .as_ref()
                    .is_some_and(|e| e.ty == vn_tir::BackendTy::Never)
                {
                    self.set_term(Terminator::Unreachable);
                }
            }
            TirStmt::Return(v) if self.inlining.last().is_some_and(|f| f.body.is_some()) => {
                let returned = self.inline_body().map(|body| body.ret_ty);
                let val = match v {
                    Some(e) => {
                        let value = self.lower_expr(e)?;
                        Some(match returned {
                            Some(ty) => self.widen_for(value, e.ty, ty),
                            None => value,
                        })
                    }
                    None => None,
                };
                self.leave_inlined(val);
            }
            TirStmt::Return(v) => {
                let returned = self
                    .running_function()
                    .map(|f| f.body_return_ty(&self.tir.types));
                let val = match v {
                    Some(e) => {
                        let value = self.lower_expr(e)?;
                        Some(match returned {
                            Some(ty) => self.widen_for(value, e.ty, ty),
                            None => value,
                        })
                    }
                    None => None,
                };
                for _ in 0..self.try_depth {
                    self.emit_effect(SsaOp::PopTry);
                }
                self.set_term(Terminator::Return(val));
            }
            TirStmt::Throw(e) => {
                let v = self.lower_expr(e)?;
                self.set_term(Terminator::Throw(v));
            }
            TirStmt::NoMatch(_) => {
                let message = self.emit(
                    SsaOp::ConstStr(std::sync::Arc::from("no match arm matched the value")),
                    BackendTy::Str,
                );
                self.throw_runtime_error(vn_core::RuntimeErrorKind::MatchError, message)?;
            }
            TirStmt::Break => {
                if let Some(c) = self.loops.last().copied() {
                    for _ in 0..self.try_depth.saturating_sub(c.try_depth) {
                        self.emit_effect(SsaOp::PopTry);
                    }
                    let from = self.current;
                    self.set_term(Terminator::Jump {
                        target: c.break_target,
                        args: vec![],
                    });
                    self.add_pred(c.break_target, from);
                }
            }
            TirStmt::Continue => {
                if let Some(c) = self.loops.last().copied() {
                    for _ in 0..self.try_depth.saturating_sub(c.try_depth) {
                        self.emit_effect(SsaOp::PopTry);
                    }
                    let from = self.current;
                    self.set_term(Terminator::Jump {
                        target: c.continue_target,
                        args: vec![],
                    });
                    self.add_pred(c.continue_target, from);
                }
            }
            TirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                let c = self.lower_expr(cond)?;
                let then_blk = self.new_block();
                let else_blk = self.new_block();
                let join = self.new_block();
                let from = self.current;
                self.set_term(Terminator::Branch {
                    cond: c,
                    then_blk,
                    then_args: vec![],
                    else_blk,
                    else_args: vec![],
                });
                self.add_pred(then_blk, from);
                self.add_pred(else_blk, from);
                self.seal_block(then_blk);
                self.seal_block(else_blk);

                self.current = then_blk;
                self.lower_block(then_body)?;
                let filled = self.filled_param_ty(cond)?;
                if self.is_open() {
                    let cur = self.current;
                    self.set_term(Terminator::Jump {
                        target: join,
                        args: vec![],
                    });
                    self.add_pred(join, cur);
                }

                self.current = else_blk;
                self.restore_supplied_param(cond, filled)?;
                self.lower_block(else_body)?;
                if self.is_open() {
                    let cur = self.current;
                    self.set_term(Terminator::Jump {
                        target: join,
                        args: vec![],
                    });
                    self.add_pred(join, cur);
                }

                self.seal_block(join);
                self.current = join;
                if self.blocks[join.0 as usize].preds.is_empty() {
                    self.set_term(Terminator::Unreachable);
                }
            }
            TirStmt::Loop { cond, body } => {
                let head = self.new_block();
                let body_blk = self.new_block();
                let exit = self.new_block();
                let from = self.current;
                self.set_term(Terminator::Jump {
                    target: head,
                    args: vec![],
                });
                self.add_pred(head, from);

                self.current = head;
                let c = self.lower_expr(cond)?;
                let branch_blk = self.current;
                self.set_term(Terminator::Branch {
                    cond: c,
                    then_blk: body_blk,
                    then_args: vec![],
                    else_blk: exit,
                    else_args: vec![],
                });
                self.add_pred(body_blk, branch_blk);
                self.add_pred(exit, branch_blk);
                self.seal_block(body_blk);

                self.loops.push(LoopCtx {
                    continue_target: head,
                    break_target: exit,
                    try_depth: self.try_depth,
                });
                self.current = body_blk;
                self.lower_block(body)?;
                if self.is_open() {
                    let closes = self.loop_body_pinned(body);
                    if !closes.is_empty() {
                        self.emit_effect(SsaOp::CloseUpvalues { vars: closes });
                    }
                    let cur = self.current;
                    self.set_term(Terminator::Jump {
                        target: head,
                        args: vec![],
                    });
                    self.add_pred(head, cur);
                }
                self.loops.pop();

                self.seal_block(head);
                self.seal_block(exit);
                self.current = exit;
            }
            TirStmt::Try {
                body,
                catch_local,
                catch_body,
            } => {
                let try_entry = self.current;
                let landing = self.new_block();
                let exit = self.new_block();

                self.emit_effect(SsaOp::Try { handler: landing });

                self.try_depth += 1;
                self.lower_block(body)?;
                self.try_depth -= 1;
                if self.is_open() {
                    self.emit_effect(SsaOp::PopTry);
                    let from = self.current;
                    self.set_term(Terminator::Jump {
                        target: exit,
                        args: vec![],
                    });
                    self.add_pred(exit, from);
                }

                self.add_pred(landing, try_entry);
                self.seal_block(landing);
                self.current = landing;
                let err = self.emit(SsaOp::CatchParam, BackendTy::Dynamic(DynReason::Boxed));
                self.store_var(SsaVar::Local(catch_local.0), err);
                self.lower_block(catch_body)?;
                if self.is_open() {
                    let from = self.current;
                    self.set_term(Terminator::Jump {
                        target: exit,
                        args: vec![],
                    });
                    self.add_pred(exit, from);
                }

                self.seal_block(exit);
                self.current = exit;
                if self.blocks[exit.0 as usize].preds.is_empty() {
                    self.set_term(Terminator::Unreachable);
                }
            }
            TirStmt::BuildClass(n) => {
                let def = self
                    .tir
                    .class_defs
                    .get(*n as usize)
                    .ok_or(OptError::Unsupported("from_tir: BuildClass index"))?
                    .clone();
                self.build_class_def(&def)?;
            }
        }
        Ok(())
    }
}
