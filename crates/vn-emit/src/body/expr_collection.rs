use super::context::FnEmitter;
use super::small_utils::prop_key_name;
use std::sync::Arc;
use vn_core::ast::{ArrayEl, ExprId, ObjectProp};
use vn_tir::{
    BackendTy, DynReason, Resolution, Span, TirArg, TirArrayEl, TirExpr, TirExprKind,
    TirObjectEntry, TirStmt,
};

impl<'a> FnEmitter<'a> {
    pub(super) fn spread_to_array(
        &mut self,
        source_id: ExprId,
        source: TirExpr,
        span: Span,
    ) -> TirExpr {
        let Some(key) = self
            .m
            .desugar
            .spread_methods
            .get(&source_id.index())
            .copied()
        else {
            return source;
        };
        let elem = match source.ty.non_nullable(self.tt) {
            BackendTy::Map(key, value) => {
                let (key, value) = (self.tt.get(key), self.tt.get(value));
                BackendTy::Tuple(self.tt.intern_list(&[key, value]))
            }
            BackendTy::Set(inner) => self.tt.get(inner),
            BackendTy::Str => BackendTy::Char,
            BackendTy::Dynamic(DynReason::Range(inner)) => self.tt.get(inner),
            BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Array(_)
            | BackendTy::Tuple(_)
            | BackendTy::Class(_)
            | BackendTy::Enum(_)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => return source,
        };
        let ty = BackendTy::Array(self.tt.intern(elem));
        self.member_call(source, Arc::from(key.name()), vec![], ty, None, span)
    }

    pub(super) fn lower_array(
        &mut self,
        elements: &[ArrayEl],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let els = elements
            .iter()
            .map(|el| match el {
                ArrayEl::Expr(e) => TirArrayEl::Expr(self.lower_expr(*e)),
                ArrayEl::Spread(e) => {
                    let source = self.lower_expr(*e);
                    TirArrayEl::Spread(self.spread_to_array(*e, source, span))
                }
                ArrayEl::Hole => TirArrayEl::Hole,
            })
            .collect();
        TirExpr {
            kind: TirExprKind::ArrayLit(els),
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn lower_tuple(
        &mut self,
        elements: &[ExprId],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let xs = elements.iter().map(|&e| self.lower_expr(e)).collect();
        TirExpr {
            kind: TirExprKind::TupleLit(xs),
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn lower_object(
        &mut self,
        properties: &[ObjectProp],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        if let BackendTy::Map(key, value) = ty.non_nullable(self.tt) {
            return self.lower_map_literal(
                properties,
                ty,
                (self.tt.get(key), self.tt.get(value)),
                span,
            );
        }
        let mut entries: Vec<TirObjectEntry> = Vec::new();
        for p in properties {
            match p {
                ObjectProp::Property { key, value, .. } => {
                    if let Some(name) = prop_key_name(key) {
                        entries.push(TirObjectEntry::Field {
                            name,
                            value: self.lower_expr(*value),
                        });
                    }
                }
                ObjectProp::Spread { argument, .. } => {
                    entries.push(TirObjectEntry::Spread(self.lower_expr(*argument)));
                }

                ObjectProp::Method {
                    key,
                    params,
                    body,
                    is_async,
                    is_generator,
                    ..
                } => {
                    if let Some(name) = prop_key_name(key) {
                        let closure = self.lower_closure(
                            params,
                            super::expr_closure::ClosureBody::Stmt(*body),
                            *is_async,
                            *is_generator,
                            BackendTy::Dynamic(DynReason::Callable),
                            None,
                            span,
                        );
                        entries.push(TirObjectEntry::Field {
                            name,
                            value: closure,
                        });
                    }
                }
            }
        }
        TirExpr {
            kind: TirExprKind::ObjectLit { entries },
            ty,
            res: Resolution::None,
            span,
        }
    }

    fn lower_map_literal(
        &mut self,
        properties: &[ObjectProp],
        ty: BackendTy,
        (key_ty, value_ty): (BackendTy, BackendTy),
        span: Span,
    ) -> TirExpr {
        let pair_ty = BackendTy::Tuple(self.tt.intern_list(&[key_ty, value_ty]));
        let pairs = properties
            .iter()
            .filter_map(|p| match p {
                ObjectProp::Property { key, value, .. } => {
                    prop_key_name(key).map(|name| (name, *value))
                }
                ObjectProp::Method { .. } | ObjectProp::Spread { .. } => None,
            })
            .map(|(name, value)| {
                let key = TirExpr {
                    kind: TirExprKind::StrLit(name),
                    ty: key_ty,
                    res: Resolution::None,
                    span,
                };
                let value = self.lower_expr(value);
                TirArrayEl::Expr(TirExpr {
                    kind: TirExprKind::TupleLit(vec![key, value]),
                    ty: pair_ty,
                    res: Resolution::None,
                    span,
                })
            })
            .collect();
        let entries = TirExpr {
            kind: TirExprKind::ArrayLit(pairs),
            ty: BackendTy::Array(self.tt.intern(pair_ty)),
            res: Resolution::None,
            span,
        };
        let factory = vn_core::abi::native_global_index(vn_core::BuiltinType::Map.name())
            .map(Resolution::NativeGlobal)
            .unwrap_or(Resolution::None);
        TirExpr {
            kind: TirExprKind::Call {
                callee: Box::new(TirExpr {
                    kind: TirExprKind::Var,
                    ty: BackendTy::Dynamic(DynReason::Callable),
                    res: factory,
                    span,
                }),
                args: vec![TirArg::Expr(entries)],
            },
            ty,
            res: Resolution::None,
            span,
        }
    }

    fn lower_value_with(
        &mut self,
        class: vn_tir::ClassId,
        object: ExprId,
        properties: &[ObjectProp],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let source = self.lower_expr(object);
        let source = self.pin(source);
        let mut given: Vec<(Arc<str>, TirExpr)> = Vec::new();
        for p in properties {
            if let ObjectProp::Property { key, value, .. } = p
                && let Some(name) = prop_key_name(key)
            {
                given.push((name, self.lower_expr(*value)));
            }
        }
        self.value_with_given(class, source, given, ty, span)
    }

    pub(super) fn value_with_given(
        &mut self,
        class: vn_tir::ClassId,
        source: TirExpr,
        mut given: Vec<(Arc<str>, TirExpr)>,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let fields: Vec<(Arc<str>, BackendTy)> = self.m.classes[class.0 as usize]
            .fields
            .iter()
            .map(|f| (f.name.clone(), f.ty))
            .collect();
        let args = fields
            .into_iter()
            .map(|(name, field_ty)| {
                let value = match given.iter().position(|(given_name, _)| *given_name == name) {
                    Some(at) => given.swap_remove(at).1,
                    None => self.field_access(source.clone(), name, field_ty, span),
                };
                TirArg::Expr(value)
            })
            .collect();
        TirExpr {
            kind: TirExprKind::New { class, args },
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn lower_with(
        &mut self,
        object: ExprId,
        properties: &[ObjectProp],
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        if let BackendTy::Class(class) = ty.non_nullable(self.tt)
            && self
                .m
                .classes
                .get(class.0 as usize)
                .is_some_and(|info| info.layout.is_value)
        {
            return self.lower_value_with(class, object, properties, ty, span);
        }
        let source = self.lower_expr(object);
        let mut given: Vec<(Arc<str>, TirExpr)> = Vec::new();
        for p in properties {
            if let ObjectProp::Property { key, value, .. } = p
                && let Some(name) = prop_key_name(key)
            {
                given.push((name, self.lower_expr(*value)));
            }
        }
        self.copy_with(source, given, ty, span)
    }

    pub(super) fn copy_with(
        &mut self,
        source: TirExpr,
        given: Vec<(Arc<str>, TirExpr)>,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let copy = self.fresh_local(ty);
        let copy_var = TirExpr {
            kind: TirExprKind::Var,
            ty,
            res: Resolution::Local(copy),
            span,
        };
        let duplicate = TirExpr {
            kind: TirExprKind::MethodCall {
                recv: Box::new(source),
                name: Arc::from(vn_core::runtime_ops::RuntimeOp::Copy.name()),
                args: Vec::new(),
            },
            ty,
            res: Resolution::NativeOp(vn_core::runtime_ops::RuntimeOp::Copy.id()),
            span,
        };
        let mut stmts = vec![TirStmt::Let {
            local: copy,
            ty,
            init: Some(duplicate),
        }];
        for (name, value) in given {
            let field_ty = self
                .class_of(ty)
                .and_then(|ci| ci.field(&name))
                .map_or(value.ty, |field| field.ty);
            let target = self.field_place(copy_var.clone(), name, field_ty, span);
            stmts.push(TirStmt::Expr(TirExpr {
                kind: TirExprKind::Assign {
                    target: Box::new(target),
                    value: Box::new(value),
                },
                ty: field_ty,
                res: Resolution::None,
                span,
            }));
        }
        TirExpr {
            kind: TirExprKind::Seq {
                stmts,
                value: Box::new(copy_var),
            },
            ty,
            res: Resolution::None,
            span,
        }
    }
}
