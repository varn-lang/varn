use super::context::FnEmitter;
use std::sync::Arc;
use vn_core::ast::ExprId;
use vn_core::BinOp;
use vn_tir::{BackendTy, DynReason, Resolution, Span, TirExpr, TirExprKind, TirUnOp};

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_decimal_kind(&self, raw: vn_core::Atom) -> Option<TirExprKind> {
        let text: Arc<str> = Arc::from(self.m.interner.resolve(raw).trim_end_matches('d'));
        Some(TirExprKind::DecimalLit(text))
    }

    pub(super) fn lower_bigint_kind(&self, raw: vn_core::Atom) -> Option<TirExprKind> {
        let text = self.m.interner.resolve(raw).trim_end_matches('n');
        let n = vn_core::numeric_big::parse_bigint_literal(text).unwrap_or_default();
        Some(TirExprKind::BigIntLit(Arc::from(n.to_string())))
    }

    pub(super) fn lower_range(
        &mut self,
        start: ExprId,
        end: ExprId,
        inclusive: bool,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let s = self.lower_expr(start);
        let en = self.lower_expr(end);
        TirExpr {
            kind: TirExprKind::RangeLit {
                start: Box::new(s),
                end: Box::new(en),
                inclusive,
            },
            ty,
            res: Resolution::None,
            span,
        }
    }

    pub(super) fn lower_is(
        &mut self,
        expression: ExprId,
        type_ann: &vn_core::ast::TypeNode,
        span: Span,
    ) -> TirExpr {
        let v = self.lower_expr(expression);
        let v = self.pin(v);
        if let BackendTy::Num(held) = v.ty
            && !held.is_default_width()
            && let Some(BackendTy::Num(tested)) = self.annotation_target(type_ann)
        {
            return bool_lit_at(held == tested, span);
        }
        self.holds_annotation(&v, type_ann, span)
    }

    pub(super) fn holds_annotation(
        &mut self,
        v: &TirExpr,
        type_ann: &vn_core::ast::TypeNode,
        span: Span,
    ) -> TirExpr {
        match self.type_test(v, type_ann, span) {
            Some(test) => test,
            None => {
                let Some(target) = self.annotation_target(type_ann) else {
                    unreachable!("the checker records the type of every tested annotation")
                };
                shape_test(v.clone(), target, span)
            }
        }
    }

    fn type_test(
        &mut self,
        v: &TirExpr,
        type_ann: &vn_core::ast::TypeNode,
        span: Span,
    ) -> Option<TirExpr> {
        use vn_core::RuntimeKind;
        let bool_ty = BackendTy::Bool;
        let tag = |name: &'static str| {
            let got = TirExpr {
                kind: TirExprKind::Unary {
                    op: TirUnOp::Scalar(vn_core::UnOp::KindOf),
                    operand: Box::new(v.clone()),
                },
                ty: BackendTy::Str,
                res: Resolution::None,
                span,
            };
            let want = TirExpr {
                kind: TirExprKind::StrLit(Arc::from(name)),
                ty: BackendTy::Str,
                res: Resolution::None,
                span,
            };
            TirExpr {
                kind: TirExprKind::Binary {
                    op: BinOp::Eq,
                    lhs: Box::new(got),
                    rhs: Box::new(want),
                },
                ty: BackendTy::Bool,
                res: Resolution::None,
                span,
            }
        };
        if !self.names_a_builtin(type_ann)
            && let Some(target) = self.annotation_target(type_ann)
            && self.holds_a_container(target)
        {
            return Some(shape_test(v.clone(), target, span));
        }
        let narrow = self
            .builtin_tag(type_ann)
            .and_then(vn_core::NumKind::of)
            .is_some_and(|kind| !kind.is_default_width());
        if narrow && let Some(target) = self.annotation_target(type_ann) {
            return Some(shape_test(v.clone(), target, span));
        }
        match &type_ann.kind {
            vn_core::TypeKind::Named(path, ()) | vn_core::TypeKind::Generic(path, _, ()) => {
                let written = path.scoped(self.m.interner);
                let written = written.as_str();
                if let Some(class) = self.class_named(written) {
                    return Some(TirExpr {
                        kind: TirExprKind::TypeTest {
                            value: Box::new(v.clone()),
                            class,
                        },
                        ty: bool_ty,
                        res: Resolution::None,
                        span,
                    });
                }
                if let Some(name) = self.builtin_tag(type_ann) {
                    return Some(tag(name));
                }
                let res = self.resolve_name(written);
                if matches!(res, Resolution::GlobalSlot(_) | Resolution::NativeGlobal(_)) {
                    return Some(TirExpr {
                        kind: TirExprKind::DynamicTypeTest {
                            value: Box::new(v.clone()),
                            class: Box::new(TirExpr {
                                kind: TirExprKind::Var,
                                ty: BackendTy::Dynamic(DynReason::Runtime),
                                res,
                                span,
                            }),
                        },
                        ty: bool_ty,
                        res: Resolution::None,
                        span,
                    });
                }
                None
            }
            vn_core::TypeKind::Union(members) => {
                let mut any = TirExpr {
                    kind: TirExprKind::BoolLit(false),
                    ty: bool_ty,
                    res: Resolution::None,
                    span,
                };
                for member in members {
                    let test = self.type_test(v, member, span)?;
                    any = TirExpr {
                        kind: TirExprKind::Select {
                            cond: Box::new(any),
                            then_val: Box::new(TirExpr {
                                kind: TirExprKind::BoolLit(true),
                                ty: bool_ty,
                                res: Resolution::None,
                                span,
                            }),
                            else_val: Box::new(test),
                        },
                        ty: bool_ty,
                        res: Resolution::None,
                        span,
                    };
                }
                Some(any)
            }
            vn_core::TypeKind::Array(_) => Some(tag(RuntimeKind::Array.name())),
            vn_core::TypeKind::Tuple(_) => Some(tag(RuntimeKind::Tuple.name())),
            vn_core::TypeKind::Fn(_) => Some(tag(RuntimeKind::Function.name())),
            vn_core::TypeKind::Primitive(_)
            | vn_core::TypeKind::Unique(..)
            | vn_core::TypeKind::Literal(_)
            | vn_core::TypeKind::This
            | vn_core::TypeKind::Record(_)
            | vn_core::TypeKind::Interface(_)
            | vn_core::TypeKind::EnumVariant { .. }
            | vn_core::TypeKind::TypePredicate { .. } => self.builtin_tag(type_ann).map(tag),
        }
    }

    fn annotation_target(&mut self, type_ann: &vn_core::ast::TypeNode) -> Option<BackendTy> {
        let resolved = self.m.annotation_types.get(&type_ann.id)?;
        Some(crate::ty::lower_type(
            resolved,
            self.m.checker_table,
            self.m.interner,
            self.tt,
            self.m.names,
        ))
    }

    fn holds_a_container(&self, ty: BackendTy) -> bool {
        let claims_arguments = |ty: BackendTy| match ty {
            BackendTy::Array(_) | BackendTy::Tuple(_) | BackendTy::Map(..) | BackendTy::Set(_) => {
                true
            }
            BackendTy::Class(_, args) | BackendTy::Enum(_, args) => args != vn_tir::TyListId::NONE,
            BackendTy::Num(kind) => !kind.is_default_width(),
            BackendTy::Unique(..)
            | BackendTy::Range(_)
            | BackendTy::Task(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
            | BackendTy::TaskHandle(_)
            | BackendTy::Fn(_) => true,
            BackendTy::Literal(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::ClassObject(_)
            | BackendTy::Record(_)
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never
            | BackendTy::Dynamic(_) => false,
        };
        match ty.non_nullable(self.tt) {
            BackendTy::Dynamic(vn_tir::DynReason::Union(id)) => {
                self.tt.contains_union(id)
                    && self
                        .tt
                        .get_union(id)
                        .iter()
                        .any(|member| claims_arguments(*member))
            }
            other @ BackendTy::Literal(_)
            | other @ BackendTy::Unique(..)
            | other @ BackendTy::Num(_)
            | other @ BackendTy::Bool
            | other @ BackendTy::Char
            | other @ BackendTy::Str
            | other @ BackendTy::Bytes
            | other @ BackendTy::Decimal
            | other @ BackendTy::BigInt
            | other @ BackendTy::Array(_)
            | other @ BackendTy::Map(..)
            | other @ BackendTy::Set(_)
            | other @ BackendTy::Range(_)
            | other @ BackendTy::ClassObject(_)
            | other @ BackendTy::GeneratorCursor(_)
            | other @ BackendTy::AsyncGeneratorCursor(_)
            | other @ BackendTy::Task(_)
            | other @ BackendTy::TaskHandle(_)
            | other @ BackendTy::Tuple(_)
            | other @ BackendTy::Class(..)
            | other @ BackendTy::Record(_)
            | other @ BackendTy::Enum(..)
            | other @ BackendTy::Fn(_)
            | other @ BackendTy::Nullable(_)
            | other @ BackendTy::Void
            | other @ BackendTy::Never
            | other @ BackendTy::Dynamic(_) => claims_arguments(other),
        }
    }

    fn names_a_builtin(&self, type_ann: &vn_core::ast::TypeNode) -> bool {
        let vn_core::TypeKind::Named(path, ()) = &type_ann.kind else {
            return false;
        };
        path.simple().is_some_and(|name| {
            let name = self.m.interner.resolve(name);
            vn_core::BuiltinType::ALL.iter().any(|b| b.name() == name)
        })
    }

    fn builtin_tag(&self, type_ann: &vn_core::ast::TypeNode) -> Option<&'static str> {
        if let Some(name) = type_ann.kind.lang_name() {
            return Some(name);
        }
        if let vn_core::TypeKind::Named(path, ()) = &type_ann.kind
            && let Some(name) = path.simple()
            && let Some(primitive) = vn_core::LangPrimitive::of(self.m.interner.resolve(name))
        {
            return Some(primitive.name());
        }
        let table = self.m.checker_table;
        self.m.annotation_types.get(&type_ann.id).and_then(|ty| {
            ty.builtin_of(table)
                .map(|b| b.runtime_kind().name())
                .or_else(|| table.get(ty.0).lang_name())
        })
    }
}

fn shape_test(value: TirExpr, target: BackendTy, span: Span) -> TirExpr {
    TirExpr {
        kind: TirExprKind::ShapeTest {
            value: Box::new(value),
            target,
        },
        ty: BackendTy::Bool,
        res: Resolution::None,
        span,
    }
}

fn bool_lit_at(value: bool, span: Span) -> TirExpr {
    TirExpr {
        kind: TirExprKind::BoolLit(value),
        ty: BackendTy::Bool,
        res: Resolution::None,
        span,
    }
}
