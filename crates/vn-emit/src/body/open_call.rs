use super::context::FnEmitter;
use std::sync::Arc;
use vn_core::ast::AstId;
use vn_tir::{
    BackendTy, DynReason, FnId, LocalId, ParamOwner, Resolution, Span, TirArg, TirExpr,
    TirExprKind, TirFunction, TirStmt, TirUpvalue,
};

const TOKEN: BackendTy = BackendTy::Dynamic(DynReason::Boxed);
const CELL: u32 = 0;
const OPENED: u32 = 1;

pub(super) struct TypeCaptures {
    pub scopes: Vec<ParamOwner>,
    pub captures: Vec<u32>,
    pub upvalues: Vec<TirUpvalue>,
}

pub(super) fn read(res: Resolution, ty: BackendTy) -> TirExpr {
    TirExpr {
        kind: TirExprKind::Var,
        ty,
        res,
        span: Span::EMPTY,
    }
}

fn hold_token(token: TirExpr) -> TirStmt {
    TirStmt::Expr(TirExpr {
        kind: TirExprKind::Assign {
            target: Box::new(read(Resolution::Upvalue(CELL), TOKEN)),
            value: Box::new(token),
        },
        ty: BackendTy::Void,
        res: Resolution::None,
        span: Span::EMPTY,
    })
}

impl FnEmitter<'_> {
    pub(super) fn capture_type_scopes(
        &mut self,
        touched: Option<usize>,
        first_upvalue: usize,
    ) -> TypeCaptures {
        let mut found = TypeCaptures {
            scopes: Vec::new(),
            captures: Vec::new(),
            upvalues: Vec::new(),
        };
        let depth = self.tt.open_depth();
        for at in (touched.unwrap_or(depth)..depth).rev() {
            let Some(owner) = self.tt.open_owner(at).cloned() else {
                continue;
            };
            let Some(held) = self.captured(&vn_core::type_args_scope_binding(at)) else {
                continue;
            };
            found
                .captures
                .push((first_upvalue + found.upvalues.len()) as u32);
            found.scopes.push(owner);
            found.upvalues.push(held);
        }
        found
    }

    fn captured(&mut self, name: &str) -> Option<TirUpvalue> {
        match self.resolve_name(name) {
            Resolution::Local(id) => {
                self.captured_locals.insert(id.0);
                Some(TirUpvalue::ParentLocal(id.0))
            }
            Resolution::Param(at) => Some(TirUpvalue::ParentParam(at)),
            Resolution::Upvalue(at) => Some(TirUpvalue::ParentUpvalue(at)),
            Resolution::None
            | Resolution::GlobalSlot(_)
            | Resolution::NativeGlobal(_)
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
            | Resolution::ByName { .. } => None,
        }
    }

    pub(super) fn lower_open_call(
        &mut self,
        call_id: AstId,
        names: Vec<Arc<str>>,
        lower: impl FnOnce(&mut Self) -> TirExpr,
    ) -> TirExpr {
        let depth = self.tt.open_depth();
        let binding: Arc<str> = Arc::from(vn_core::type_args_scope_binding(depth));
        let cell = self.bind_local(Arc::clone(&binding), TOKEN);
        self.pending.push(TirStmt::Let {
            local: cell,
            ty: TOKEN,
            init: Some(TirExpr {
                kind: TirExprKind::NullLit,
                ty: TOKEN,
                res: Resolution::None,
                span: Span::EMPTY,
            }),
        });
        let held = self.tt.take_outermost_touched();
        self.tt.open_params(ParamOwner::Closure(call_id), names);
        let opened = lower(self);
        self.tt.close_params();
        let inside = self.tt.take_outermost_touched().filter(|at| *at < depth);
        self.tt.restore_outermost_touched(held);
        self.tt.restore_outermost_touched(inside);
        for scope in &mut self.scopes {
            if scope.get(&binding) == Some(&cell) {
                scope.remove(&binding);
            }
        }
        self.close_over_token(cell, opened)
    }

    fn close_over_token(&mut self, cell: LocalId, opened: TirExpr) -> TirExpr {
        let (ty, span) = (opened.ty, opened.span);
        let BackendTy::Fn(sig) = ty else {
            return opened;
        };
        let Some(signature) = self.tt.signature(sig).cloned() else {
            return opened;
        };
        let function = self.bind_local(Arc::from("<open-function>"), ty);
        self.pending.push(TirStmt::Let {
            local: function,
            ty,
            init: Some(opened),
        });
        self.captured_locals.insert(cell.0);
        self.captured_locals.insert(function.0);

        let token = signature.params.len() as u32;
        let last = signature.params.len().saturating_sub(1);
        let mut args: Vec<TirArg> = signature
            .params
            .iter()
            .enumerate()
            .map(|(at, param)| {
                let given = read(Resolution::Param(at as u32), *param);
                if signature.has_rest && at == last {
                    TirArg::Spread(given)
                } else {
                    TirArg::Expr(given)
                }
            })
            .collect();
        if !signature.has_rest {
            args.push(TirArg::Expr(read(Resolution::Param(token), TOKEN)));
        }
        let call = TirExpr {
            kind: TirExprKind::Call {
                callee: Box::new(read(Resolution::Upvalue(OPENED), ty)),
                args,
            },
            ty: signature.return_ty,
            res: Resolution::None,
            span,
        };
        let (outer, caught, result) = (LocalId(0), LocalId(1), LocalId(2));
        let restore = || hold_token(read(Resolution::Local(outer), TOKEN));
        let mut locals = vec![TOKEN, TOKEN];
        let returns = !matches!(signature.return_ty, BackendTy::Void);
        let run = if returns {
            locals.push(signature.return_ty);
            vec![
                TirStmt::Let {
                    local: result,
                    ty: signature.return_ty,
                    init: Some(call),
                },
                restore(),
                TirStmt::Return(Some(read(Resolution::Local(result), signature.return_ty))),
            ]
        } else {
            vec![TirStmt::Expr(call), restore(), TirStmt::Return(None)]
        };
        let body = vec![
            TirStmt::Let {
                local: outer,
                ty: TOKEN,
                init: Some(read(Resolution::Upvalue(CELL), TOKEN)),
            },
            hold_token(read(Resolution::Param(token), TOKEN)),
            TirStmt::Try {
                body: run,
                catch_local: caught,
                catch_body: vec![
                    restore(),
                    TirStmt::Throw(read(Resolution::Local(caught), TOKEN)),
                ],
            },
        ];
        let mut params = signature.params.clone();
        params.push(TOKEN);
        let func = FnId(self.closure_base + self.out_closures.len() as u32);
        self.out_closures.push(TirFunction {
            name: Arc::from(vn_core::well_known::CLOSURE_NAME),
            sig,
            params,
            return_ty: signature.return_ty,
            locals,
            bindings: Vec::new(),
            body,
            has_this: false,
            this_class: None,
            is_async: false,
            is_generator: false,
            has_rest: signature.has_rest,
            force_inline: false,
            type_args_param: Some(token),
            type_captures: Vec::new(),
            type_scopes: Vec::new(),
        });
        TirExpr {
            kind: TirExprKind::Closure {
                func,
                upvalues: vec![
                    TirUpvalue::ParentLocal(cell.0),
                    TirUpvalue::ParentLocal(function.0),
                ],
            },
            ty,
            res: Resolution::None,
            span,
        }
    }
}
