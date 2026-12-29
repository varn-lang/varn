use super::context::{Builder, InlineFrame, Result};
use crate::ssa::ir::Value;
use crate::OptError;
use vn_tir::TirStmt;
use vn_tir::{BackendTy, DynReason};
use vn_types::ssa::SsaOp;

fn creates_closure(e: &vn_tir::TirExpr) -> bool {
    matches!(e.kind, vn_tir::TirExprKind::Closure { .. })
        || vn_tir::children::child_exprs(e)
            .into_iter()
            .any(creates_closure)
}

impl<'m> Builder<'m> {
    pub(super) fn super_method_slot(&self, name: &str) -> Option<u16> {
        let f = self.self_fn?;
        let this = self.tir.function(f)?.this_class?;
        let info = self.tir.class(this)?;
        let parent = info.parent?;
        self.tir.class(parent)?.method_slot(name)
    }

    pub(super) fn super_chain_ctorless(&self) -> bool {
        const CONSTRUCTOR: &str = vn_core::TokenKind::Constructor.as_str();
        let Some(f) = self.self_fn else { return false };
        let Some(this) = self.tir.function(f).and_then(|tf| tf.this_class) else {
            return false;
        };
        let Some(info) = self.tir.class(this) else {
            return false;
        };
        let Some(parent) = info.parent else {
            return false;
        };
        let mut cur = self.class_def(parent);
        for _ in 0..self.tir.class_defs.len() {
            let Some(def) = cur else { return false };
            if !def.decorators.is_empty() {
                return false;
            }
            if def.instance_member(CONSTRUCTOR).is_some() {
                return false;
            }
            match def.parent {
                Some(p) => cur = self.class_def(p),
                None => return def.super_class.is_none(),
            }
        }
        false
    }

    pub(super) fn lower_effects(&mut self, args: &[vn_tir::TirArg]) -> Result<()> {
        let (vals, any_spread) = self.lower_spreadable(args)?;
        if any_spread {
            self.emit(
                SsaOp::BuildArraySpread {
                    elements: vals,
                    storage: vn_core::ArrayStorage::Boxed,
                },
                BackendTy::Dynamic(DynReason::Boxed),
            );
        }
        Ok(())
    }

    pub(super) fn lower_call(
        &mut self,
        callee: Value,
        args: &[vn_tir::TirArg],
        ty: BackendTy,
    ) -> Result<Value> {
        self.lower_call_typed(callee, args, ty, None)
    }

    pub(super) fn lower_call_typed(
        &mut self,
        callee: Value,
        args: &[vn_tir::TirArg],
        ty: BackendTy,
        callee_ty: Option<BackendTy>,
    ) -> Result<Value> {
        let mut vals: Vec<vn_types::ssa::SsaSpread<Value>> = Vec::with_capacity(args.len());
        let mut any_spread = false;
        for a in args {
            match a {
                vn_tir::TirArg::Expr(e) => vals.push(vn_types::ssa::SsaSpread {
                    value: self.lower_expr(e)?,
                    spread: false,
                }),
                vn_tir::TirArg::Spread(e) => {
                    any_spread = true;
                    vals.push(vn_types::ssa::SsaSpread {
                        value: self.lower_expr(e)?,
                        spread: true,
                    });
                }
                vn_tir::TirArg::Named { value, .. } => vals.push(vn_types::ssa::SsaSpread {
                    value: self.lower_expr(value)?,
                    spread: false,
                }),
            }
        }
        if any_spread {
            let spread = SsaOp::CallSpread {
                callee,
                receiver: None,
                args: vals,
            };
            Ok(self.emit(spread, ty))
        } else {
            let mut plain: Vec<Value> = vals.into_iter().map(|a| a.value).collect();
            let shape = callee_ty
                .and_then(|callee_ty| self.declared_call_shape(callee_ty, args, &mut plain));
            Ok(self.emit(
                SsaOp::Call {
                    callee,
                    args: plain,
                    shape,
                },
                ty,
            ))
        }
    }

    pub(super) fn declared_call_shape(
        &mut self,
        callee_ty: BackendTy,
        passed: &[vn_tir::TirArg],
        args: &mut Vec<Value>,
    ) -> Option<u32> {
        let BackendTy::Fn(sig) = callee_ty else {
            return None;
        };
        let signature = self.tir.signature(sig)?.clone();
        let takes_type_args = matches!(
            passed.last(),
            Some(vn_tir::TirArg::Expr(vn_tir::TirExpr {
                kind: vn_tir::TirExprKind::TypeArgs(_),
                ..
            }))
        );
        if signature.has_rest && takes_type_args {
            return None;
        }
        let arity = signature.params.len() + usize::from(takes_type_args);
        let fixed = arity - usize::from(signature.has_rest);
        if !signature.has_rest && args.len() > arity {
            return None;
        }
        let mut params: Vec<_> = signature
            .params
            .iter()
            .map(|param| self.slot_kind(*param))
            .collect();
        if takes_type_args {
            params.push(vn_types::register_meta::SlotKind::Dynamic);
        }
        let ret = self.slot_kind(signature.return_ty);
        let must_be_present = if signature.has_rest {
            &params[args.len().min(fixed)..fixed]
        } else {
            &params[args.len()..]
        };
        if must_be_present.iter().any(|kind| {
            matches!(
                kind,
                vn_types::register_meta::SlotKind::Int
                    | vn_types::register_meta::SlotKind::U64
                    | vn_types::register_meta::SlotKind::Float
                    | vn_types::register_meta::SlotKind::Bool
                    | vn_types::register_meta::SlotKind::Char
            )
        }) {
            return None;
        }
        let rest = if signature.has_rest {
            let rest_ty = *signature.params.last()?;
            Some(vn_types::mir::CallRest {
                fixed: u16::try_from(fixed).ok()?,
                storage: self.array_storage(rest_ty),
            })
        } else {
            None
        };
        let missing = fixed.saturating_sub(args.len());
        let missing = if signature.has_rest {
            missing
        } else {
            params.len() - args.len()
        };
        for _ in 0..missing {
            let null = self.emit(SsaOp::ConstNull, BackendTy::Dynamic(DynReason::Boxed));
            args.push(null);
        }
        let shape = vn_types::mir::CallShape { params, ret, rest };
        let index = self
            .call_shapes
            .iter()
            .position(|known| *known == shape)
            .unwrap_or_else(|| {
                self.call_shapes.push(shape);
                self.call_shapes.len() - 1
            });
        u32::try_from(index).ok()
    }

    pub(super) fn try_lower_self_call(
        &mut self,
        args: &[vn_tir::TirArg],
        ty: BackendTy,
    ) -> Result<Option<Value>> {
        let Some(f) = self.self_fn else {
            return Ok(None);
        };
        let Some(tf) = self.tir.function(f) else {
            return Ok(None);
        };
        let declared = tf.params.len();
        if tf.is_async
            || tf.is_generator
            || args.len() != declared
            || args.iter().any(|a| matches!(a, vn_tir::TirArg::Spread(_)))
        {
            return Ok(None);
        }
        let argv = self.lower_args(args)?;
        Ok(Some(self.emit(SsaOp::SelfCall { args: argv }, ty)))
    }

    pub(super) fn try_inline_direct_call(
        &mut self,
        f: vn_tir::FnId,
        args: &[vn_tir::TirArg],
        site: vn_tir::inlinable::CallSite,
        call_ty: BackendTy,
    ) -> Result<Option<Value>> {
        if self.mode == crate::from_tir::CompileMode::Debuggable {
            return Ok(None);
        }
        let force = self
            .tir
            .function(f)
            .map(|tf| tf.force_inline)
            .unwrap_or(false);
        if self.inlining.iter().any(|frame| frame.func == f) || Some(f) == self.self_fn {
            if force {
                return Err(crate::OptError::Unsupported(
                    "`@inline` cannot apply to recursive functions",
                ));
            }
            return Ok(None);
        }
        if self.inlining.len() >= 4 && !force {
            return Ok(None);
        }
        let Some(tf) = self.tir.function(f) else {
            return Ok(None);
        };
        if !site.runs_in_place(tf) || tf.is_generator || tf.has_rest || tf.has_this {
            if force {
                return Err(crate::OptError::Unsupported(
                    "`@inline` applies to an async function only where it is awaited, and never to generator, rest or this-bound functions",
                ));
            }
            return Ok(None);
        }
        if !force && !vn_tir::inlinable::body_inlinable(tf, site, false) {
            return Ok(None);
        }
        if !tf.locals.is_empty() || tf.body.len() != 1 {
            return self.try_inline_body_call(f, args, site, call_ty, force, None, None);
        }
        let TirStmt::Return(Some(ref ret_expr)) = tf.body[0] else {
            return self.try_inline_body_call(f, args, site, call_ty, force, None, None);
        };
        if args.len() != tf.params.len()
            || args.iter().any(|a| matches!(a, vn_tir::TirArg::Spread(_)))
        {
            if force {
                return Err(crate::OptError::Unsupported(
                    "`@inline` cannot apply to spread or arity-mismatched calls",
                ));
            }
            return Ok(None);
        }
        if creates_closure(ret_expr) {
            if force {
                return Err(crate::OptError::Unsupported(
                    "`@inline` cannot apply to functions that create closures",
                ));
            }
            return Ok(None);
        }

        let mut argv = Vec::with_capacity(args.len());
        for a in args {
            let e = match a {
                vn_tir::TirArg::Expr(e) => e,
                vn_tir::TirArg::Named { value, .. } => value,
                vn_tir::TirArg::Spread(_) => return Ok(None),
            };
            argv.push(self.lower_inlined_arg(e)?);
        }

        self.push_inline(InlineFrame {
            func: f,
            params: argv,
            this: None,
            body: None,
            captures: None,
        });
        if let Some(offset) = super::stmt::stmt_offset(&tf.body[0]) {
            self.set_line_at(offset);
        }
        let res = self.lower_expr(ret_expr);
        self.pop_inline();

        let v = res?;
        let v = self.widen_for(v, ret_expr.ty, call_ty);
        let coerced = self.coerce(v, call_ty);
        Ok(Some(coerced))
    }

    pub(super) fn lower_inlined_arg(&mut self, arg: &vn_tir::TirExpr) -> Result<Value> {
        let boxed = matches!(
            arg.ty,
            vn_tir::BackendTy::Nullable(_) | vn_tir::BackendTy::Dynamic(_)
        );
        let precise = match &arg.kind {
            vn_tir::TirExprKind::Cast { operand } if boxed && !operand.ty.remembers_its_type() => {
                operand.as_ref()
            }
            vn_tir::TirExprKind::IntLit(_)
            | vn_tir::TirExprKind::FloatLit(_)
            | vn_tir::TirExprKind::BoolLit(_)
            | vn_tir::TirExprKind::StrLit(_)
            | vn_tir::TirExprKind::CharLit(_)
            | vn_tir::TirExprKind::NullLit
            | vn_tir::TirExprKind::Var
            | vn_tir::TirExprKind::Binary { .. }
            | vn_tir::TirExprKind::Unary { .. }
            | vn_tir::TirExprKind::Field { .. }
            | vn_tir::TirExprKind::Index { .. }
            | vn_tir::TirExprKind::Call { .. }
            | vn_tir::TirExprKind::MethodCall { .. }
            | vn_tir::TirExprKind::Assign { .. }
            | vn_tir::TirExprKind::ArrayLit(_)
            | vn_tir::TirExprKind::TupleLit(_)
            | vn_tir::TirExprKind::ObjectLit { .. }
            | vn_tir::TirExprKind::Await { .. }
            | vn_tir::TirExprKind::Yield { .. }
            | vn_tir::TirExprKind::Discriminant { .. }
            | vn_tir::TirExprKind::VariantName { .. }
            | vn_tir::TirExprKind::VariantPayload { .. }
            | vn_tir::TirExprKind::TypeTest { .. }
            | vn_tir::TirExprKind::KindTest { .. }
            | vn_tir::TirExprKind::DynamicTypeTest { .. }
            | vn_tir::TirExprKind::ShapeTest { .. }
            | vn_tir::TirExprKind::Cast { .. }
            | vn_tir::TirExprKind::Checked { .. }
            | vn_tir::TirExprKind::Closure { .. }
            | vn_tir::TirExprKind::New { .. }
            | vn_tir::TirExprKind::MakeVariant { .. }
            | vn_tir::TirExprKind::Select { .. }
            | vn_tir::TirExprKind::Seq { .. }
            | vn_tir::TirExprKind::Length { .. }
            | vn_tir::TirExprKind::SuperCall { .. }
            | vn_tir::TirExprKind::SuperMethodCall { .. }
            | vn_tir::TirExprKind::SuperField { .. }
            | vn_tir::TirExprKind::DecimalLit(_)
            | vn_tir::TirExprKind::BigIntLit(_)
            | vn_tir::TirExprKind::RangeLit { .. }
            | vn_tir::TirExprKind::TypeArgs(_)
            | vn_tir::TirExprKind::ExtensionCall { .. }
            | vn_tir::TirExprKind::BindExtension { .. } => arg,
        };
        self.lower_expr(precise)
    }

    pub(super) fn lower_spreadable(
        &mut self,
        args: &[vn_tir::TirArg],
    ) -> Result<(Vec<vn_types::ssa::SsaSpread<Value>>, bool)> {
        let mut vals = Vec::with_capacity(args.len());
        let mut any_spread = false;
        for a in args {
            let (expr, spread) = match a {
                vn_tir::TirArg::Expr(e) | vn_tir::TirArg::Named { value: e, .. } => (e, false),
                vn_tir::TirArg::Spread(e) => (e, true),
            };
            any_spread |= spread;
            vals.push(vn_types::ssa::SsaSpread {
                value: self.lower_expr(expr)?,
                spread,
            });
        }
        Ok((vals, any_spread))
    }

    pub(super) fn lower_tagged_args(&mut self, args: &[vn_tir::TirArg]) -> Result<Vec<Value>> {
        let mut lowered = self.lower_args(args)?;
        for (value, arg) in lowered.iter_mut().zip(args) {
            *value = self.tagged(*value, arg.value().ty);
        }
        Ok(lowered)
    }

    pub(super) fn tagged(&mut self, value: Value, held: BackendTy) -> Value {
        self.widen_for(value, held, BackendTy::Dynamic(vn_tir::DynReason::Boxed))
    }

    pub(super) fn lower_args(&mut self, args: &[vn_tir::TirArg]) -> Result<Vec<Value>> {
        let mut out = Vec::with_capacity(args.len());
        for a in args {
            match a {
                vn_tir::TirArg::Expr(e) => out.push(self.lower_expr(e)?),
                vn_tir::TirArg::Named { value, .. } => out.push(self.lower_expr(value)?),
                vn_tir::TirArg::Spread(_) => {
                    return Err(OptError::Unsupported("from_tir: spread in this position"))
                }
            }
        }
        Ok(out)
    }
}
