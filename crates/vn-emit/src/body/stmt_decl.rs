use super::context::FnEmitter;
use super::expr_closure::ClosureBody;
use super::match_pattern::MatchDest;
use super::small_utils::placeholder;
use crate::ty::lower_type;
use std::sync::Arc;
use vn_core::ast::{ExprKind, Pattern, VarKind};
use vn_tir::{BackendTy, DynReason, Resolution, Span, TirExpr, TirExprKind, TirStmt};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_decl_stmt(&mut self, decl: &vn_core::ast::Decl) -> Vec<TirStmt> {
        use vn_core::ast::{Decl, ExportDecl};
        let unwrapped = match decl {
            Decl::Export(ExportDecl::Decl { declaration, .. }) => declaration.as_ref(),
            other @ Decl::Variable(_)
            | other @ Decl::Function(_)
            | other @ Decl::Class(_)
            | other @ Decl::Interface(_)
            | other @ Decl::TypeAlias(_)
            | other @ Decl::Enum(_)
            | other @ Decl::Namespace(_)
            | other @ Decl::Import(_)
            | other @ Decl::Export(_)
            | other @ Decl::Extension(_) => other,
        };

        if let Decl::Function(f) = unwrapped {
            let dyn_ty = self
                .declared_ty(f.id_at.offset)
                .unwrap_or_else(|| unreachable!("the checker types every declaration"));
            let local = self.bind_local(Arc::from(self.m.interner.resolve(f.id)), dyn_ty);
            let own_scope = self.open_function_params(f);
            let closure = self.lower_closure(
                Some(f.id),
                &f.params,
                ClosureBody::Stmt(f.body),
                f.modifiers.is_async,
                f.modifiers.is_generator,
                dyn_ty,
                self.m.declared_types.get(&f.id_at.offset).copied(),
                own_scope,
                Span::EMPTY,
            );
            self.tt.close_params();
            let mut stmts = vec![TirStmt::Let {
                local,
                ty: dyn_ty,
                init: Some(closure),
            }];
            for d in f.decorators.iter().rev().filter(|d| {
                !vn_core::ast::decorators::is_builtin(self.ast_arena, self.m.interner, d)
            }) {
                let prev = TirExpr {
                    kind: TirExprKind::Var,
                    ty: dyn_ty,
                    res: Resolution::Local(local),
                    span: Span::EMPTY,
                };
                let deco = self.lower_expr(d.expression);
                let applied = super::super::decorators::apply_one_decorator(self, prev, deco);
                stmts.extend(std::mem::take(&mut self.pending));
                stmts.push(TirStmt::Expr(TirExpr {
                    kind: TirExprKind::Assign {
                        target: Box::new(TirExpr {
                            kind: TirExprKind::Var,
                            ty: dyn_ty,
                            res: Resolution::Local(local),
                            span: Span::EMPTY,
                        }),
                        value: Box::new(applied),
                    },
                    ty: BackendTy::Void,
                    res: Resolution::None,
                    span: Span::EMPTY,
                }));
                stmts.extend(std::mem::take(&mut self.pending));
            }
            return stmts;
        }

        if let Decl::Namespace(ns) = unwrapped {
            let fields: Vec<vn_tir::ShapeField> = ns
                .body
                .iter()
                .filter_map(|m| {
                    let Decl::Export(ExportDecl::Decl { declaration, .. }) = m else {
                        return None;
                    };
                    let Decl::Function(f) = declaration.as_ref() else {
                        return None;
                    };
                    let ty = self.declared_ty(f.id_at.offset)?;
                    Some(vn_tir::ShapeField {
                        name: Arc::from(self.m.interner.resolve(f.id)),
                        ty,
                        optional: false,
                        readonly: true,
                    })
                })
                .collect();
            let dyn_ty = BackendTy::Record(self.tt.intern_shape(fields));
            let local = self.bind_local(Arc::from(self.m.interner.resolve(ns.id)), dyn_ty);
            let mut entries: Vec<vn_tir::TirObjectEntry> = Vec::new();
            let mut pre: Vec<TirStmt> = Vec::new();
            for m in &ns.body {
                let Decl::Export(ExportDecl::Decl { declaration, .. }) = m else {
                    continue;
                };
                if let Decl::Function(f) = declaration.as_ref() {
                    let declared = self
                        .declared_ty(f.id_at.offset)
                        .unwrap_or_else(|| unreachable!("the checker types every declaration"));
                    let own_scope = self.open_function_params(f);
                    let closure = self.lower_closure(
                        Some(f.id),
                        &f.params,
                        ClosureBody::Stmt(f.body),
                        f.modifiers.is_async,
                        f.modifiers.is_generator,
                        declared,
                        self.m.declared_types.get(&f.id_at.offset).copied(),
                        own_scope,
                        Span::EMPTY,
                    );
                    self.tt.close_params();
                    let mut value = closure;
                    for d in f.decorators.iter().rev().filter(|d| {
                        !vn_core::ast::decorators::is_builtin(self.ast_arena, self.m.interner, d)
                    }) {
                        let deco = self.lower_expr(d.expression);
                        value = super::super::decorators::apply_one_decorator(self, value, deco);
                        pre.extend(std::mem::take(&mut self.pending));
                    }
                    entries.push(vn_tir::TirObjectEntry {
                        name: Arc::from(self.m.interner.resolve(f.id)),
                        value,
                    });
                }
            }
            let obj = TirExpr {
                kind: TirExprKind::ObjectLit { entries },
                ty: dyn_ty,
                res: Resolution::None,
                span: Span::EMPTY,
            };
            pre.push(TirStmt::Let {
                local,
                ty: dyn_ty,
                init: Some(obj),
            });
            return pre;
        }
        let v = match decl {
            Decl::Variable(v) => v,
            Decl::Export(ExportDecl::Decl { declaration, .. }) => match declaration.as_ref() {
                Decl::Variable(v) => v,
                Decl::Function(_)
                | Decl::Class(_)
                | Decl::Interface(_)
                | Decl::TypeAlias(_)
                | Decl::Enum(_)
                | Decl::Namespace(_)
                | Decl::Import(_)
                | Decl::Export(_)
                | Decl::Extension(_) => return vec![],
            },
            Decl::Function(_)
            | Decl::Class(_)
            | Decl::Interface(_)
            | Decl::TypeAlias(_)
            | Decl::Enum(_)
            | Decl::Namespace(_)
            | Decl::Import(_)
            | Decl::Export(_)
            | Decl::Extension(_) => return vec![],
        };
        let mut out = Vec::new();
        for d in &v.declarators {
            match &d.id {
                Pattern::Identifier { name, .. } => {
                    let name_str = self.m.interner.resolve(*name);
                    if let Some(init) = d.init
                        && let ExprKind::Match { subject, cases } = &self.ast_arena.expr(init).kind
                    {
                        let (subject, cases) = (*subject, cases);
                        let ty = self
                            .expr_table
                            .get(&init.index())
                            .map(|e| {
                                let names = self.m.names;
                                let table = self.m.checker_table;
                                let interner = self.m.interner;
                                lower_type(&e.ty, table, interner, self.tt, names)
                            })
                            .unwrap_or_else(|| unreachable!("the checker types every declaration"));
                        let local = self.bind_local(Arc::from(name_str), ty);
                        out.push(TirStmt::Let {
                            local,
                            ty,
                            init: None,
                        });
                        out.extend(std::mem::take(&mut self.pending));
                        out.extend(self.lower_match(subject, cases, MatchDest::Assign(local)));
                        continue;
                    }

                    let prebound = {
                        let closure = d.init.filter(|e| {
                            matches!(
                                self.ast_arena.expr(*e).kind,
                                ExprKind::Arrow { .. } | ExprKind::Function { .. }
                            )
                        });
                        let is_global =
                            self.at_module_scope() && self.m.globals.contains_key(name_str);
                        if let Some(closure) = closure
                            && !is_global
                        {
                            let ty = self.expr_ty(closure);
                            Some(self.bind_local(Arc::from(name_str), ty))
                        } else {
                            None
                        }
                    };

                    let init = d.init.map(|e| self.lower_expr(e));

                    let ty =
                        d.type_ann
                            .as_ref()
                            .and_then(|t| self.m.annotation_types.get(&t.id))
                            .map(|resolved| {
                                lower_type(
                                    resolved,
                                    self.m.checker_table,
                                    self.m.interner,
                                    self.tt,
                                    self.m.names,
                                )
                            })
                            .filter(|t| {
                                v.kind == VarKind::Let
                                    || match t {
                                        BackendTy::Fn(_)
                                        | BackendTy::Record(_)
                                        | BackendTy::Dynamic(
                                            DynReason::Declared | DynReason::Opaque,
                                        ) => true,
                                        BackendTy::Dynamic(
                                            DynReason::HostBoundary
                                            | DynReason::Union(_)
                                            | DynReason::IndexSignature
                                            | DynReason::Interface(_)
                                            | DynReason::CoreMember
                                            | DynReason::Spread
                                            | DynReason::Generic
                                            | DynReason::Param(_)
                                            | DynReason::Boxed
                                            | DynReason::Runtime,
                                        ) => false,
                                        BackendTy::Unique(..)
                                        | BackendTy::Literal(_)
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
                                        | BackendTy::Task(_)
                                        | BackendTy::GeneratorCursor(_)
                                        | BackendTy::AsyncGeneratorCursor(_)
                                        | BackendTy::ClassObject(_)
                                        | BackendTy::TaskHandle(_)
                                        | BackendTy::Tuple(_)
                                        | BackendTy::Class(..)
                                        | BackendTy::Enum(..)
                                        | BackendTy::Nullable(_)
                                        | BackendTy::Void
                                        | BackendTy::Never => true,
                                    }
                            })
                            .or_else(|| init.as_ref().map(|e| e.ty))
                            .unwrap_or_else(|| unreachable!("the checker types every declaration"));
                    let init = init.map(|e| {
                        let e = self.retyped_variant(e, ty.non_nullable(self.tt));
                        self.guard_dynamic(e, ty)
                    });
                    out.extend(std::mem::take(&mut self.pending));

                    if self.at_module_scope()
                        && prebound.is_none()
                        && let Some(&slot) = self.m.globals.get(name_str)
                    {
                        let value = init.unwrap_or(TirExpr {
                            kind: TirExprKind::NullLit,
                            ty,
                            res: Resolution::None,
                            span: Span::EMPTY,
                        });
                        let target = TirExpr {
                            kind: TirExprKind::Var,
                            ty,
                            res: Resolution::GlobalSlot(slot),
                            span: Span::EMPTY,
                        };
                        out.push(TirStmt::Expr(TirExpr {
                            kind: TirExprKind::Assign {
                                target: Box::new(target),
                                value: Box::new(value),
                            },
                            ty: BackendTy::Void,
                            res: Resolution::None,
                            span: Span::EMPTY,
                        }));
                        continue;
                    }

                    let local =
                        prebound.unwrap_or_else(|| self.bind_local(Arc::from(name_str), ty));
                    out.push(TirStmt::Let { local, ty, init });
                }

                pat @ Pattern::Array { .. }
                | pat @ Pattern::Object { .. }
                | pat @ Pattern::Assignment { .. }
                | pat @ Pattern::Rest { .. } => {
                    let src = match d.init {
                        Some(init) => self.lower_expr(init),
                        None => placeholder(),
                    };
                    out.extend(std::mem::take(&mut self.pending));
                    let src = self.hoist(src);
                    out.extend(std::mem::take(&mut self.pending));
                    self.bind_pattern(pat, src, &mut out);
                }
            }
        }
        out
    }
}
