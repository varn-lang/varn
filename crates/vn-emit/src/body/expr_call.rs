use super::call_contract::Callee;
use super::context::FnEmitter;
use std::sync::Arc;
use vn_core::ast::{Arg, AstId, ExprId, ExprKind};
use vn_tir::{BackendTy, Resolution, Span, TirArg, TirExpr, TirExprKind, TirUnOp};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_optional_call(
        &mut self,
        call_id: AstId,
        callee: ExprId,
        args: &[Arg],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let value = self.lower_callee(callee);
        let value = self.pin(value);
        let is_null = TirExpr {
            kind: TirExprKind::Unary {
                op: TirUnOp::IsNull,
                operand: Box::new(value.clone()),
            },
            ty: BackendTy::Bool,
            res: Resolution::None,
            span,
        };
        let present = TirExpr {
            ty: value.ty.non_nullable(self.tt),
            ..value
        };
        let mark = self.pending.len();
        let targs = self.lower_call_args(call_id, args);
        let callee_sig = self.callee_signature(callee);
        let (target, targs) = self.settle_args(
            Some(call_id),
            Callee::Value(present),
            targs,
            callee_sig,
            span,
        );
        let call = TirExpr {
            kind: TirExprKind::Call {
                callee: Box::new(target.into_expr()),
                args: targs,
            },
            ty: ty.non_nullable(self.tt),
            res: Resolution::None,
            span,
        };
        let call = self.sealed_since(mark, call);
        self.null_or(is_null, call, span)
    }

    pub(super) fn lower_call(
        &mut self,
        call_id: AstId,
        callee: ExprId,
        args: &[Arg],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        if matches!(self.ast_arena.expr(callee).kind, ExprKind::Super) {
            let targs = self.lower_call_args(call_id, args);
            let targs = self.settle_super_args(
                call_id,
                vn_core::TokenKind::Constructor.as_str(),
                targs,
                span,
            );
            return TirExpr {
                kind: TirExprKind::SuperCall { args: targs },
                ty,
                res: Resolution::None,
                span,
            };
        }

        if let ExprKind::Member {
            object,
            property,
            computed: false,
            ..
        } = &self.ast_arena.expr(callee).kind
        {
            let (object, property) = (*object, *property);
            if matches!(self.ast_arena.expr(object).kind, ExprKind::Super)
                && let Some(name) = Self::member_name(self.ast_arena, property, self.m.interner)
            {
                let targs = self.lower_call_args(call_id, args);
                let targs = self.settle_super_args(call_id, &name, targs, span);
                let reached = if self.has_own_this() {
                    None
                } else {
                    self.inherited_member(&name, false, span)
                };
                if let Some(callee) = reached {
                    return TirExpr {
                        kind: TirExprKind::Call {
                            callee: Box::new(callee),
                            args: targs,
                        },
                        ty,
                        res: Resolution::None,
                        span,
                    };
                }
                return TirExpr {
                    kind: TirExprKind::SuperMethodCall { name, args: targs },
                    ty,
                    res: Resolution::None,
                    span,
                };
            }
        }

        if let Some(variant) = self.bare_variant_call(call_id, callee, args, ty, span) {
            return variant;
        }
        if let Some((name, key)) = self.named_call_target(callee) {
            let c = self.lower_callee(callee);
            let shadowed = matches!(
                c.res,
                Resolution::Local(_) | Resolution::Param(_) | Resolution::Upvalue(_)
            );
            let c = self.held_before_args(call_id, args, c);
            let targs = self.lower_call_args(call_id, args);
            let callee_sig = self.callee_signature(callee);
            let (c, targs) = if matches!(c.res, Resolution::NativeGlobal(_)) {
                (c, self.guard_args(Some(call_id), targs, callee_sig))
            } else {
                let (target, targs) =
                    self.settle_args(Some(call_id), Callee::Value(c), targs, callee_sig, span);
                (target.into_expr(), targs)
            };
            let all_positional = targs.iter().all(|a| matches!(a, TirArg::Expr(_)));
            let signature = callee_sig.and_then(|sig| self.tt.signature(sig));
            let takes_rest = signature.is_none_or(|sig| sig.has_rest);
            let known_signature = signature.is_some();
            let mut targs = targs;
            let known = name
                .and_then(|atom| self.known_fn(atom))
                .filter(|_| !shadowed);
            if let Some(known) = known.filter(|_| all_positional && known_signature) {
                targs = self.complete_known_call(targs, call_id, callee_sig, known);
            } else if known_signature
                && !matches!(c.res, Resolution::NativeGlobal(_))
                && !self.m.math_intrinsics.contains_key(key.as_ref())
                && self.m.desugar.typed_calls.contains(&call_id)
            {
                targs = self.pass_type_args(targs, call_id, callee_sig, all_positional);
            }
            let res = match known {
                Some((fn_id, arity))
                    if all_positional
                        && !takes_rest
                        && arity as usize == targs.len()
                        && !name.is_some_and(|atom| self.m.decorated_fns.contains(&atom)) =>
                {
                    Resolution::DirectFn(vn_tir::FnId(fn_id))
                }
                _ if all_positional
                    && !shadowed
                    && self.m.math_intrinsics.contains_key(key.as_ref()) =>
                {
                    Resolution::Intrinsic(self.m.math_intrinsics[key.as_ref()] as u16)
                }
                _ if all_positional
                    && !shadowed
                    && let Some(resolved) =
                        self.native_resolution(key.as_ref(), &targs, callee_sig) =>
                {
                    resolved
                }
                _ => match c.res {
                    Resolution::NativeGlobal(idx) => Resolution::NativeGlobal(idx),
                    Resolution::None
                    | Resolution::Local(_)
                    | Resolution::Param(_)
                    | Resolution::Upvalue(_)
                    | Resolution::GlobalSlot(_)
                    | Resolution::ModuleSlot { .. }
                    | Resolution::FieldSlot(_)
                    | Resolution::StaticField(_)
                    | Resolution::InterfaceMember(_)
                    | Resolution::RecordSlot(_)
                    | Resolution::VtableSlot(_)
                    | Resolution::DirectFn(_)
                    | Resolution::Intrinsic(_)
                    | Resolution::NativeOp(_)
                    | Resolution::NativeDecode { .. }
                    | Resolution::EnumVariant { .. }
                    | Resolution::ByName { .. } => Resolution::None,
                },
            };
            return TirExpr {
                kind: TirExprKind::Call {
                    callee: Box::new(c),
                    args: targs,
                },
                ty,
                res,
                span,
            };
        }

        if let Some(call) = self.lower_namespace_call(call_id, callee, args, ty, span) {
            return call;
        }

        let (object, property, optional) = match &self.ast_arena.expr(callee).kind {
            ExprKind::Member {
                object,
                property,
                computed: false,
                optional,
            } => (*object, *property, *optional),
            ExprKind::IntLiteral { .. }
            | ExprKind::FloatLiteral { .. }
            | ExprKind::BigIntLiteral { .. }
            | ExprKind::DecimalLiteral { .. }
            | ExprKind::StrLiteral { .. }
            | ExprKind::CharLiteral { .. }
            | ExprKind::BoolLiteral { .. }
            | ExprKind::NullLiteral
            | ExprKind::Template { .. }
            | ExprKind::TaggedTemplate { .. }
            | ExprKind::Identifier { .. }
            | ExprKind::Missing
            | ExprKind::This
            | ExprKind::ImportMeta(_)
            | ExprKind::Super
            | ExprKind::Array { .. }
            | ExprKind::Object { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Update { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Member { .. }
            | ExprKind::Call { .. }
            | ExprKind::New { .. }
            | ExprKind::Function { .. }
            | ExprKind::Arrow { .. }
            | ExprKind::Sequence { .. }
            | ExprKind::Paren { .. }
            | ExprKind::Await { .. }
            | ExprKind::Yield { .. }
            | ExprKind::Spread { .. }
            | ExprKind::Pipeline { .. }
            | ExprKind::Range { .. }
            | ExprKind::NonNull { .. }
            | ExprKind::Try { .. }
            | ExprKind::As { .. }
            | ExprKind::Match { .. }
            | ExprKind::Is { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => {
                return self.by_name_call(call_id, callee, args, ty, span)
            }
        };
        let Some(name) = Self::member_name(self.ast_arena, property, self.m.interner) else {
            return self.by_name_call(call_id, callee, args, ty, span);
        };

        if let Some(mangled) = self.m.desugar.extension_calls.get(&span.start).cloned() {
            let recv = self.lower_expr(object);
            let recv = self.held_before_args(call_id, args, recv);
            let mut targs = self.lower_call_args(call_id, args);
            if self.m.desugar.typed_extensions.contains(&span.start)
                && targs.iter().all(|a| matches!(a, TirArg::Expr(_)))
            {
                let callee_sig = self.callee_signature(callee);
                targs = self.fill_omitted(targs, Some(call_id), callee_sig);
                if let Some(declared) = callee_sig
                    .and_then(|sig| self.tt.signature(sig))
                    .map(|sig| sig.params.len())
                {
                    self.pad_to(&mut targs, declared);
                    let received = self
                        .m
                        .desugar
                        .extension_type_args
                        .get(&span.start)
                        .cloned()
                        .unwrap_or_default();
                    targs.push(TirArg::Expr(self.type_args_with(call_id, received)));
                }
            }
            return TirExpr {
                kind: TirExprKind::ExtensionCall {
                    func: mangled,
                    recv: Box::new(recv),
                    args: targs,
                },
                ty,
                res: Resolution::None,
                span,
            };
        }

        let recv = self.lower_expr(object);
        if let Some((enum_id, tag)) = self.enum_variant_of(&recv, &name) {
            let vargs = self.lower_call_args(call_id, args);
            return super::enum_variant::make_variant(enum_id, tag, vargs, ty, span);
        }
        if optional {
            let recv = self.pin(recv);
            let is_null = TirExpr {
                kind: TirExprKind::Unary {
                    op: TirUnOp::IsNull,
                    operand: Box::new(recv.clone()),
                },
                ty: BackendTy::Bool,
                res: Resolution::None,
                span,
            };
            let present = TirExpr {
                ty: recv.ty.non_nullable(self.tt),
                ..recv
            };
            let mark = self.pending.len();
            let targs = self.lower_call_args(call_id, args);
            let ty = ty.non_nullable(self.tt);
            let checked = self.checked_signature(call_id, ty);
            let call = if self.record_slot(present.ty, &name).is_some() {
                self.call_record_field(call_id, callee, present, name, targs, ty, span)
            } else {
                self.member_call(present, name, targs, ty, checked, Some(call_id), span)
            };
            let call = self.sealed_since(mark, call);
            return self.null_or(is_null, call, span);
        }
        let recv = self.held_before_args(call_id, args, recv);
        let targs = self.lower_call_args(call_id, args);
        if self.record_slot(recv.ty, &name).is_some() {
            return self.call_record_field(call_id, callee, recv, name, targs, ty, span);
        }
        let checked = self.checked_signature(call_id, ty);
        self.member_call(recv, name, targs, ty, checked, Some(call_id), span)
    }

    fn call_record_field(
        &mut self,
        call_id: AstId,
        callee: ExprId,
        recv: TirExpr,
        name: Arc<str>,
        targs: Vec<TirArg>,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let read = self.expr_ty(callee).non_nullable(self.tt);
        let field = self.member_access(recv, name, read, span, true);
        self.call_value(call_id, callee, field, targs, ty, span)
    }

    fn type_args_of(&mut self, call_id: AstId) -> TirExpr {
        self.type_args_with(call_id, Vec::new())
    }

    fn type_args_with(&mut self, call_id: AstId, mut chosen: Vec<vn_sem::types::Type>) -> TirExpr {
        chosen.extend(
            self.m
                .desugar
                .call_type_args
                .get(&call_id)
                .cloned()
                .unwrap_or_default(),
        );
        self.type_args_of_chosen(chosen)
    }

    pub(super) fn type_args_of_chosen(&mut self, chosen: Vec<vn_sem::types::Type>) -> TirExpr {
        let args = chosen
            .iter()
            .map(|ty| {
                crate::ty::lower_type(
                    ty,
                    self.m.checker_table,
                    self.m.interner,
                    self.tt,
                    self.m.names,
                )
            })
            .collect();
        TirExpr {
            kind: TirExprKind::TypeArgs(args),
            ty: BackendTy::Dynamic(vn_tir::DynReason::Boxed),
            res: Resolution::None,
            span: Span::EMPTY,
        }
    }

    pub(super) fn pass_type_args(
        &mut self,
        targs: Vec<TirArg>,
        call_id: AstId,
        callee_sig: Option<vn_tir::SigId>,
        positional: bool,
    ) -> Vec<TirArg> {
        let Some((declared, has_rest)) = callee_sig
            .and_then(|sig| self.tt.signature(sig))
            .map(|sig| (sig.params.len(), sig.has_rest))
        else {
            return targs;
        };
        let mut targs = targs;
        if positional {
            targs = self.fill_omitted(targs, Some(call_id), callee_sig);
            self.pad_to(&mut targs, declared - usize::from(has_rest));
        }
        targs.push(TirArg::Expr(self.type_args_of(call_id)));
        targs
    }

    pub(super) fn push_type_args(
        &mut self,
        targs: &mut Vec<TirArg>,
        call: Option<AstId>,
        callee_sig: Option<vn_tir::SigId>,
    ) {
        let Some(call_id) = call else {
            return;
        };
        if let Some((declared, has_rest)) = callee_sig
            .and_then(|sig| self.tt.signature(sig))
            .map(|sig| (sig.params.len(), sig.has_rest))
        {
            if targs.iter().all(|arg| matches!(arg, TirArg::Expr(_))) {
                self.pad_to(targs, declared - usize::from(has_rest));
            }
            targs.push(TirArg::Expr(self.type_args_of(call_id)));
        }
    }

    fn pad_to(&mut self, targs: &mut Vec<TirArg>, declared: usize) {
        while targs.len() < declared {
            targs.push(TirArg::Expr(TirExpr {
                kind: TirExprKind::NullLit,
                ty: crate::ty::NULL_TY,
                res: Resolution::None,
                span: Span::EMPTY,
            }));
        }
    }

    pub(super) fn complete_known_call(
        &mut self,
        targs: Vec<TirArg>,
        call_id: AstId,
        callee_sig: Option<vn_tir::SigId>,
        (fn_id, arity): (u32, u32),
    ) -> Vec<TirArg> {
        let mut targs = self.fill_omitted(targs, Some(call_id), callee_sig);
        let typed = self.m.typed_fns.contains(&fn_id);
        let has_rest = callee_sig
            .and_then(|sig| self.tt.signature(sig))
            .is_some_and(|sig| sig.has_rest);
        let fixed = arity as usize - usize::from(has_rest);
        while targs.len() + usize::from(typed) < fixed {
            targs.push(TirArg::Expr(TirExpr {
                kind: TirExprKind::NullLit,
                ty: crate::ty::NULL_TY,
                res: Resolution::None,
                span: Span::EMPTY,
            }));
        }
        if typed {
            targs.push(TirArg::Expr(self.type_args_of(call_id)));
        }
        targs
    }
}
