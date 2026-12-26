use super::context::FnEmitter;
use crate::ty::lower_type;
use std::sync::Arc;
use vn_core::ast::ExprId;
use vn_tir::{
    BackendTy, FnId, Resolution, Span, TirArg, TirExpr, TirExprKind, TirFunction, TirStmt,
};

impl FnEmitter<'_> {
    pub(super) fn bind_value_type_args(&mut self, e: ExprId, value: TirExpr) -> TirExpr {
        let Some(instance) = self.m.desugar.value_instances.get(&e.index()).cloned() else {
            return value;
        };
        let chosen = instance.args;
        let BackendTy::Fn(sig) = value.ty else {
            return value;
        };
        let is_global = matches!(
            value.res,
            Resolution::DirectFn(_) | Resolution::GlobalSlot(_) | Resolution::ModuleSlot { .. }
        );
        let takes_token = match value.res {
            Resolution::DirectFn(id) => self.m.typed_fns.contains(&id.0),
            Resolution::GlobalSlot(_) | Resolution::ModuleSlot { .. } => true,
            Resolution::None
            | Resolution::Local(_)
            | Resolution::Param(_)
            | Resolution::Upvalue(_)
            | Resolution::NativeGlobal(_)
            | Resolution::FieldSlot(_)
            | Resolution::StaticField(_)
            | Resolution::InterfaceMember(_)
            | Resolution::RecordSlot(_)
            | Resolution::VtableSlot(_)
            | Resolution::Intrinsic(_)
            | Resolution::NativeOp(_)
            | Resolution::NativeDecode { .. }
            | Resolution::EnumVariant { .. }
            | Resolution::ByName { .. } => false,
        };
        let Some(generic) = self.tt.signature(sig).cloned() else {
            return value;
        };
        if !is_global || !takes_token || generic.has_rest {
            return value;
        }
        let instantiated = match lower_type(
            &instance.ty,
            self.m.checker_table,
            self.m.interner,
            self.tt,
            self.m.names,
        ) {
            BackendTy::Fn(at) => self.tt.signature(at).cloned().map(|found| (at, found)),
            BackendTy::Literal(_)
            | BackendTy::Unique(..)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Array(_)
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
            | BackendTy::Enum(..)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => None,
        };
        let (sig, signature) = match instantiated {
            Some((at, found)) if found.params.len() == generic.params.len() && !found.has_rest => {
                (at, found)
            }
            Some(_) | None => (sig, generic),
        };
        let token = self.type_args_of_chosen(chosen);
        let span = value.span;
        let ty = BackendTy::Fn(sig);
        let mut args: Vec<TirArg> = signature
            .params
            .iter()
            .enumerate()
            .map(|(at, param)| {
                TirArg::Expr(TirExpr {
                    kind: TirExprKind::Var,
                    ty: *param,
                    res: Resolution::Param(at as u32),
                    span: Span::EMPTY,
                })
            })
            .collect();
        args.push(TirArg::Expr(token));
        let call = TirExpr {
            kind: TirExprKind::Call {
                callee: Box::new(value),
                args,
            },
            ty: signature.return_ty,
            res: Resolution::None,
            span,
        };
        let body = if matches!(signature.return_ty, BackendTy::Void) {
            vec![TirStmt::Expr(call), TirStmt::Return(None)]
        } else {
            vec![TirStmt::Return(Some(call))]
        };
        let func = FnId(self.closure_base + self.out_closures.len() as u32);
        self.out_closures.push(TirFunction {
            name: Arc::from(vn_core::well_known::CLOSURE_NAME),
            sig,
            params: signature.params.clone(),
            return_ty: signature.return_ty,
            locals: Vec::new(),
            bindings: Vec::new(),
            body,
            has_this: false,
            this_class: None,
            is_async: false,
            is_generator: false,
            has_rest: false,
            force_inline: false,
            type_args_param: None,
            type_captures: Vec::new(),
            type_scopes: Vec::new(),
        });
        TirExpr {
            kind: TirExprKind::Closure {
                func,
                upvalues: Vec::new(),
            },
            ty,
            res: Resolution::None,
            span,
        }
    }
}

impl FnEmitter<'_> {
    pub(super) fn bind_extension(
        &mut self,
        property: ExprId,
        func: Arc<str>,
        recv: TirExpr,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let at = self.ast_arena.expr(property).range.start.offset;
        let plain = |recv: TirExpr, func: Arc<str>| TirExpr {
            kind: TirExprKind::BindExtension {
                func,
                recv: Box::new(recv),
            },
            ty,
            res: Resolution::None,
            span,
        };
        let Some(mut chosen) = self.m.desugar.bound_type_args.get(&at).cloned() else {
            return plain(recv, func);
        };
        let BackendTy::Fn(sig) = ty else {
            return plain(recv, func);
        };
        let Some(signature) = self.tt.signature(sig).cloned() else {
            return plain(recv, func);
        };
        if signature.has_rest {
            return plain(recv, func);
        }
        chosen.extend(
            self.m
                .desugar
                .value_instances
                .get(&property.index())
                .map(|instance| instance.args.clone())
                .unwrap_or_default(),
        );
        let receiver_ty = recv.ty;
        let receiver_local = self.bind_local(Arc::from("<bound-receiver>"), receiver_ty);
        let token_ty = BackendTy::Dynamic(vn_tir::DynReason::Boxed);
        let token_local = self.bind_local(Arc::from("<bound-types>"), token_ty);
        let token = self.type_args_of_chosen(chosen);
        self.pending.push(TirStmt::Let {
            local: receiver_local,
            ty: receiver_ty,
            init: Some(recv),
        });
        self.pending.push(TirStmt::Let {
            local: token_local,
            ty: token_ty,
            init: Some(token),
        });
        self.captured_locals.insert(receiver_local.0);
        self.captured_locals.insert(token_local.0);
        let upvalue = |at: u32, ty: BackendTy| TirExpr {
            kind: TirExprKind::Var,
            ty,
            res: Resolution::Upvalue(at),
            span: Span::EMPTY,
        };
        let mut args: Vec<TirArg> = signature
            .params
            .iter()
            .enumerate()
            .map(|(at, param)| {
                TirArg::Expr(TirExpr {
                    kind: TirExprKind::Var,
                    ty: *param,
                    res: Resolution::Param(at as u32),
                    span: Span::EMPTY,
                })
            })
            .collect();
        args.push(TirArg::Expr(upvalue(1, token_ty)));
        let call = TirExpr {
            kind: TirExprKind::ExtensionCall {
                func,
                recv: Box::new(upvalue(0, receiver_ty)),
                args,
            },
            ty: signature.return_ty,
            res: Resolution::None,
            span,
        };
        let body = if matches!(signature.return_ty, BackendTy::Void) {
            vec![TirStmt::Expr(call), TirStmt::Return(None)]
        } else {
            vec![TirStmt::Return(Some(call))]
        };
        let closure = FnId(self.closure_base + self.out_closures.len() as u32);
        self.out_closures.push(TirFunction {
            name: Arc::from(vn_core::well_known::CLOSURE_NAME),
            sig,
            params: signature.params.clone(),
            return_ty: signature.return_ty,
            locals: Vec::new(),
            bindings: Vec::new(),
            body,
            has_this: false,
            this_class: None,
            is_async: false,
            is_generator: false,
            has_rest: false,
            force_inline: false,
            type_args_param: None,
            type_captures: Vec::new(),
            type_scopes: Vec::new(),
        });
        TirExpr {
            kind: TirExprKind::Closure {
                func: closure,
                upvalues: vec![
                    vn_tir::TirUpvalue::ParentLocal(receiver_local.0),
                    vn_tir::TirUpvalue::ParentLocal(token_local.0),
                ],
            },
            ty,
            res: Resolution::None,
            span,
        }
    }
}
