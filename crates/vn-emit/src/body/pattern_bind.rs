use super::context::FnEmitter;
use super::small_utils::int_lit;
use std::sync::Arc;
use vn_core::ast::Pattern;
use vn_core::BinOp;
use vn_tir::{
    BackendTy, DynReason, Resolution, Span, TirArg, TirExpr, TirExprKind, TirStmt, TirUnOp,
};

impl<'a> FnEmitter<'a> {
    pub fn destructure_params(
        &mut self,
        params: &[vn_core::ast::Param],
        param_tys: &[BackendTy],
    ) -> Vec<TirStmt> {
        let mut out = Vec::new();
        for (i, p) in params.iter().enumerate() {
            if let Some(def) = p.default {
                let pvar = || TirExpr {
                    kind: TirExprKind::Var,
                    ty: param_tys[i],
                    res: Resolution::Param(i as u32),
                    span: Span::EMPTY,
                };
                let is_null = TirExpr {
                    kind: TirExprKind::Unary {
                        op: TirUnOp::IsNull,
                        operand: Box::new(pvar()),
                    },
                    ty: BackendTy::Bool,
                    res: Resolution::None,
                    span: Span::EMPTY,
                };
                let value = self.lower_expr(def);
                let declared = p
                    .type_ann
                    .as_ref()
                    .and_then(|ann| self.m.annotation_types.get(&ann.id))
                    .map(|resolved| {
                        crate::ty::lower_type(
                            resolved,
                            self.m.checker_table,
                            self.m.interner,
                            self.tt,
                            self.m.names,
                        )
                    });
                let value = match declared {
                    Some(declared) => self.widened(value, declared),
                    None => value,
                };
                let assign = TirExpr {
                    kind: TirExprKind::Assign {
                        target: Box::new(pvar()),
                        value: Box::new(value),
                    },
                    ty: BackendTy::Void,
                    res: Resolution::None,
                    span: Span::EMPTY,
                };
                out.append(&mut self.pending);
                out.push(TirStmt::If {
                    cond: is_null,
                    then_body: vec![TirStmt::Expr(assign)],
                    else_body: vec![],
                });
            }

            if matches!(p.pattern, Pattern::Identifier { .. }) {
                continue;
            }
            let src = TirExpr {
                kind: TirExprKind::Var,
                ty: param_tys[i],
                res: Resolution::Param(i as u32),
                span: Span::EMPTY,
            };
            self.bind_pattern(&p.pattern, src, &mut out);
        }
        out
    }

    pub(super) fn is_placeholder(&self, pat: &Pattern) -> bool {
        if let Pattern::Identifier { name, .. } = pat {
            self.m.interner.resolve(*name) == vn_core::TokenKind::Placeholder.as_str()
        } else {
            false
        }
    }

    pub(super) fn bind_pattern(&mut self, pat: &Pattern, src: TirExpr, out: &mut Vec<TirStmt>) {
        match pat {
            Pattern::Identifier { .. } if self.is_placeholder(pat) => {
                out.push(TirStmt::Expr(src));
            }
            Pattern::Identifier { name, .. } => {
                let ty = src.ty;
                let local = self.bind_local(Arc::from(self.m.interner.resolve(*name)), ty);
                out.push(TirStmt::Let {
                    local,
                    ty,
                    init: Some(src),
                });
            }
            Pattern::Object {
                properties, rest, ..
            } => {
                for prop in properties {
                    let key = Arc::from(self.m.interner.resolve(prop.key));
                    let field = self.field_read(&src, key);
                    self.bind_pattern(&prop.value, field, out);
                }
                if let Some(rest_pat) = rest {
                    let skip: Vec<Arc<str>> = properties
                        .iter()
                        .map(|p| Arc::from(self.m.interner.resolve(p.key)))
                        .collect();
                    let rest_obj = TirExpr {
                        kind: TirExprKind::ObjectRest {
                            object: Box::new(src.clone()),
                            skip_keys: skip,
                        },
                        ty: BackendTy::Dynamic(DynReason::Declared),
                        res: Resolution::None,
                        span: src.span,
                    };
                    self.bind_pattern(rest_pat, rest_obj, out);
                }
            }
            Pattern::Array { elements, rest, .. } => {
                for (i, slot) in elements.iter().enumerate() {
                    let Some(el) = slot else { continue };
                    let idx = self.element_read(&src, i);
                    let read = if matches!(el.pattern, Pattern::Assignment { .. }) {
                        self.element_if_present(src.clone(), i, idx)
                    } else {
                        idx
                    };
                    self.bind_pattern(&el.pattern, read, out);
                }

                if let Some(rest_pat) = rest {
                    let tail = self.tail_read(&src, elements.len());
                    self.bind_pattern(rest_pat, tail, out);
                }
            }
            Pattern::Assignment { left, right, .. } => {
                let def = self.lower_expr(*right);
                out.extend(std::mem::take(&mut self.pending));
                let target_ty = if def.ty == src.ty.non_nullable(self.tt) {
                    def.ty
                } else {
                    src.ty
                };
                let is_null = TirExpr {
                    kind: TirExprKind::Unary {
                        op: TirUnOp::IsNull,
                        operand: Box::new(src.clone()),
                    },
                    ty: BackendTy::Bool,
                    res: Resolution::None,
                    span: src.span,
                };
                let value = TirExpr {
                    kind: TirExprKind::Select {
                        cond: Box::new(is_null),
                        then_val: Box::new(self.cast_to(def, target_ty)),
                        else_val: Box::new(self.cast_to(src.clone(), target_ty)),
                    },
                    ty: target_ty,
                    res: Resolution::None,
                    span: src.span,
                };
                self.bind_pattern(left, value, out);
            }

            Pattern::Rest { argument, .. } => self.bind_pattern(argument, src, out),
        }
    }

    pub(super) fn element_read(&mut self, src: &TirExpr, i: usize) -> TirExpr {
        let tuple_elems = if let BackendTy::Tuple(slots) = src.ty.non_nullable(self.tt)
            && self.tt.contains_list(slots)
        {
            Some(self.tt.get_list(slots).to_vec())
        } else {
            None
        };
        let ty = tuple_elems
            .as_ref()
            .and_then(|els| els.get(i).copied())
            .unwrap_or_else(|| match src.ty.non_nullable(self.tt) {
                BackendTy::Array(e) => self.tt.get(e),
                BackendTy::Str => BackendTy::Str,
                BackendTy::Unique(..)
                | BackendTy::Literal(_)
                | BackendTy::Num(_)
                | BackendTy::Bool
                | BackendTy::Char
                | BackendTy::Bytes
                | BackendTy::Decimal
                | BackendTy::BigInt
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
                | BackendTy::Enum(..)
                | BackendTy::Fn(_)
                | BackendTy::Nullable(_)
                | BackendTy::Void
                | BackendTy::Never => unreachable!(
                    "the checker only destructures sequences by position, not {:?}",
                    src.ty
                ),
                element @ BackendTy::Dynamic(_) => element,
            });
        TirExpr {
            kind: TirExprKind::Index {
                object: Box::new(src.clone()),
                index: Box::new(int_lit(i as i64)),
            },
            ty,
            res: Resolution::None,
            span: src.span,
        }
    }

    pub(super) fn tail_read(&mut self, src: &TirExpr, from: usize) -> TirExpr {
        if let BackendTy::Tuple(slots) = src.ty.non_nullable(self.tt)
            && self.tt.contains_list(slots)
        {
            let slots = self.tt.get_list(slots).to_vec();
            let items = (from..slots.len())
                .map(|i| self.element_read(src, i))
                .collect();
            let tail: Vec<BackendTy> = slots.into_iter().skip(from).collect();
            return TirExpr {
                kind: TirExprKind::TupleLit(items),
                ty: BackendTy::Tuple(self.tt.intern_list(&tail)),
                res: Resolution::None,
                span: src.span,
            };
        }
        self.member_call(
            src.clone(),
            Arc::from(vn_core::MemberKey::Slice.name()),
            vec![TirArg::Expr(int_lit(from as i64))],
            src.ty,
            None,
            None,
            src.span,
        )
    }

    pub(super) fn field_read(&mut self, src: &TirExpr, key: Arc<str>) -> TirExpr {
        let ty = self.member_ty(src.ty, &key);
        self.field_access(src.clone(), key, ty, src.span)
    }

    fn member_ty(&mut self, recv: BackendTy, name: &str) -> BackendTy {
        match recv.non_nullable(self.tt) {
            BackendTy::Record(id) => {
                let field = self
                    .tt
                    .get_shape(id)
                    .iter()
                    .find(|f| f.name.as_ref() == name)
                    .map(|f| (f.ty, f.optional));
                match field {
                    Some((ty, true)) if !matches!(ty, BackendTy::Nullable(_)) => {
                        BackendTy::Nullable(self.tt.intern(ty))
                    }
                    Some((ty, _)) => ty,
                    None => BackendTy::Dynamic(DynReason::Declared),
                }
            }
            BackendTy::Class(c, _) => self
                .m
                .classes
                .get(c.0 as usize)
                .and_then(|info| info.field(name))
                .map(|f| f.ty)
                .unwrap_or(BackendTy::Dynamic(DynReason::Declared)),
            BackendTy::Dynamic(reason) => BackendTy::Dynamic(reason),
            BackendTy::Unique(..)
            | BackendTy::Literal(_)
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
            | BackendTy::Task(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::ClassObject(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Tuple(_)
            | BackendTy::Enum(..)
            | BackendTy::Fn(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never => BackendTy::Dynamic(DynReason::Declared),
        }
    }

    fn element_if_present(&mut self, arr: TirExpr, i: usize, elem: TirExpr) -> TirExpr {
        let span = arr.span;
        let read_ty = match elem.ty {
            BackendTy::Nullable(_) | BackendTy::Dynamic(_) => elem.ty,
            t @ BackendTy::Unique(..)
            | t @ BackendTy::Literal(_)
            | t @ BackendTy::Num(vn_core::NumKind::Int(_))
            | t @ BackendTy::Num(vn_core::NumKind::Float(_))
            | t @ BackendTy::Bool
            | t @ BackendTy::Char
            | t @ BackendTy::Str
            | t @ BackendTy::Bytes
            | t @ BackendTy::Decimal
            | t @ BackendTy::BigInt
            | t @ BackendTy::Array(_)
            | t @ BackendTy::Map(..)
            | t @ BackendTy::Set(_)
            | t @ BackendTy::Range(_)
            | t @ BackendTy::Task(_)
            | t @ BackendTy::GeneratorCursor(_)
            | t @ BackendTy::AsyncGeneratorCursor(_)
            | t @ BackendTy::ClassObject(_)
            | t @ BackendTy::TaskHandle(_)
            | t @ BackendTy::Tuple(_)
            | t @ BackendTy::Class(..)
            | t @ BackendTy::Record(_)
            | t @ BackendTy::Enum(..)
            | t @ BackendTy::Fn(_)
            | t @ BackendTy::Void
            | t @ BackendTy::Never => BackendTy::Nullable(self.tt.intern(t)),
        };
        let len = self.field_access(
            arr,
            Arc::from(vn_core::MemberKey::Length.name()),
            BackendTy::INT,
            span,
        );
        let present = TirExpr {
            kind: TirExprKind::Binary {
                op: BinOp::Lt,
                lhs: Box::new(int_lit(i as i64)),
                rhs: Box::new(len),
            },
            ty: BackendTy::Bool,
            res: Resolution::None,
            span,
        };
        TirExpr {
            kind: TirExprKind::Select {
                cond: Box::new(present),
                then_val: Box::new(self.cast_to(elem, read_ty)),
                else_val: Box::new(TirExpr {
                    kind: TirExprKind::NullLit,
                    ty: read_ty,
                    res: Resolution::None,
                    span,
                }),
            },
            ty: read_ty,
            res: Resolution::None,
            span,
        }
    }
}
