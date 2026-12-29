use super::context::{Builder, Captures, InlineBody, InlineFrame, Result};
use crate::ssa::ir::{SsaVar, Terminator, Value};
use crate::OptError;
use vn_tir::inlinable::CallSite;
use vn_tir::{BackendTy, FnId, TirArg, TirFunction};
use vn_types::ssa::SsaOp;

pub(super) const LOCAL_SPAN: u32 = 1024;
const RESULT_SLOT: u32 = LOCAL_SPAN - 1;

fn body_inlinable(tf: &TirFunction, site: CallSite, force: bool, closure: bool) -> bool {
    tf.locals.len() + tf.params.len() < RESULT_SLOT as usize
        && if closure {
            vn_tir::inlinable::closure_body_inlinable(tf, site)
        } else {
            vn_tir::inlinable::body_inlinable(tf, site, force)
        }
}

fn takes_plain(tf: &TirFunction, args: &[TirArg], bound: bool) -> bool {
    args.len() == tf.params.len()
        && tf.has_this == bound
        && !args.iter().any(|a| matches!(a, TirArg::Spread(_)))
}

impl<'m> Builder<'m> {
    pub(super) fn inline_body(&self) -> Option<&InlineBody> {
        self.inlining.last().and_then(|frame| frame.body.as_ref())
    }

    pub(super) fn local_var(&self, id: u32) -> SsaVar {
        let base = self.inline_body().map_or(0, |body| body.base);
        SsaVar::Local(base + id)
    }

    pub(super) fn inlined_param_var(&self, index: u32) -> Option<SsaVar> {
        let body = self.inline_body()?;
        Some(SsaVar::Local(body.param_base + index))
    }

    pub(super) fn try_inline_body_call(
        &mut self,
        f: FnId,
        args: &[TirArg],
        site: CallSite,
        call_ty: BackendTy,
        force: bool,
        this: Option<Value>,
        captures: Option<Captures>,
    ) -> Result<Option<Value>> {
        if self.mode == crate::from_tir::CompileMode::Debuggable {
            return Ok(None);
        }
        let tir = self.tir;
        let Some(tf) = tir.function(f) else {
            return Ok(None);
        };
        if !takes_plain(tf, args, this.is_some())
            || !body_inlinable(tf, site, force, captures.is_some())
        {
            if force {
                return Err(OptError::Unsupported(
                    "`@inline` needs a body without closures, try, yield or default parameters",
                ));
            }
            return Ok(None);
        }

        let mut argv = Vec::with_capacity(args.len());
        for a in args {
            let e = match a {
                TirArg::Expr(e) | TirArg::Named { value: e, .. } => e,
                TirArg::Spread(_) => return Ok(None),
            };
            argv.push(self.lower_inlined_arg(e)?);
        }
        self.inline_lowered_body(f, argv, call_ty, this, captures)
            .map(Some)
    }

    pub(super) fn method_inlinable(&self, f: FnId, args: &[TirArg], site: CallSite) -> bool {
        self.tir
            .function(f)
            .is_some_and(|tf| takes_plain(tf, args, true) && body_inlinable(tf, site, false, false))
    }

    pub(super) fn function_inlinable(&self, f: FnId, args: &[TirArg], site: CallSite) -> bool {
        self.self_fn != Some(f)
            && !self.inlining.iter().any(|frame| frame.func == f)
            && self.tir.function(f).is_some_and(|tf| {
                tf.type_args_param.is_none()
                    && tf.type_scopes.is_empty()
                    && takes_plain(tf, args, false)
                    && body_inlinable(tf, site, false, true)
            })
    }

    pub(super) fn closure_inlinable(&self, f: FnId, arity: usize) -> bool {
        self.mode != crate::from_tir::CompileMode::Debuggable
            && self.tir.function(f).is_some_and(|tf| {
                !tf.has_this
                    && tf.params.len() == arity
                    && body_inlinable(tf, CallSite::Called, false, true)
            })
    }

    pub(super) fn inline_lowered_body(
        &mut self,
        f: FnId,
        argv: Vec<Value>,
        call_ty: BackendTy,
        this: Option<Value>,
        captures: Option<Captures>,
    ) -> Result<Value> {
        let tf = self.tir.function(f).ok_or(OptError::Unsupported(
            "from_tir: inlined function is missing",
        ))?;
        self.inline_serial += 1;
        let base = self.inline_serial * LOCAL_SPAN;
        let param_base = base + tf.locals.len() as u32;
        for (i, v) in argv.iter().enumerate() {
            self.store_var(SsaVar::Local(param_base + i as u32), *v);
        }
        let exit = self.new_block();
        self.push_inline(InlineFrame {
            func: f,
            params: argv,
            this,
            body: Some(InlineBody {
                base,
                param_base,
                exit,
                result: SsaVar::Local(base + RESULT_SLOT),
                ret_ty: tf.body_return_ty(&self.tir.types),
            }),
            captures,
        });
        let lowered = self.lower_block(&tf.body);
        if lowered.is_ok() && self.is_open() {
            self.leave_inlined(None);
        }
        let frame = self.pop_inline();
        lowered?;

        let body = frame
            .and_then(|f| f.body)
            .ok_or(OptError::Unsupported("from_tir: inlined body has no frame"))?;
        self.seal_block(body.exit);
        self.current = body.exit;
        if self.blocks[body.exit.0 as usize].preds.is_empty() {
            let dead = self.emit(SsaOp::ConstNull, call_ty);
            self.set_term(Terminator::Unreachable);
            return Ok(dead);
        }
        let result = self.read_var(body.result, body.exit)?;
        Ok(self.coerce(result, call_ty))
    }

    pub(super) fn leave_inlined(&mut self, value: Option<Value>) {
        let Some(body) = self.inline_body() else {
            return;
        };
        let (exit, result, ret_ty) = (body.exit, body.result, body.ret_ty);
        let value = match value {
            Some(v) => v,
            None => self.zero_value(ret_ty),
        };
        let value = self.coerce(value, ret_ty);
        self.store_var(result, value);
        let from = self.current;
        self.set_term(Terminator::Jump {
            target: exit,
            args: vec![],
        });
        self.add_pred(exit, from);
    }

    pub(super) fn zero_value(&mut self, ty: BackendTy) -> Value {
        match ty {
            BackendTy::Unique(..) | BackendTy::Literal(_) => self.zero_value(ty.representation()),
            BackendTy::Num(vn_core::NumKind::Int(_)) => self.int_literal(0, ty),
            BackendTy::Num(vn_core::NumKind::Float(_)) => self.emit(SsaOp::ConstFloat(0.0), ty),
            BackendTy::Bool => self.emit(SsaOp::ConstBool(false), ty),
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
            | BackendTy::Array(..)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(..)
            | BackendTy::Record(_)
            | BackendTy::Nullable(_) => self.emit(SsaOp::ConstNull, ty),
        }
    }
}
