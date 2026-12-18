use super::context::FnEmitter;
use super::small_utils::int_lit;
use std::sync::Arc;
use vn_core::ast::{AstArena, ExprId, ExprKind};
use vn_core::AtomInterner;
use vn_core::BinOp;
use vn_tir::{BackendTy, Resolution, Span, TirArg, TirExpr, TirExprKind};

impl<'a> FnEmitter<'a> {
    pub(super) fn member_name(
        ast_arena: &AstArena,
        property: ExprId,
        interner: &AtomInterner,
    ) -> Option<Arc<str>> {
        match &ast_arena.expr(property).kind {
            ExprKind::Identifier { name } => Some(Arc::from(interner.resolve(*name))),
            ExprKind::StrLiteral { value } => Some(Arc::from(value.as_str())),
            ExprKind::IntLiteral { .. }
            | ExprKind::FloatLiteral { .. }
            | ExprKind::BigIntLiteral { .. }
            | ExprKind::DecimalLiteral { .. }
            | ExprKind::CharLiteral { .. }
            | ExprKind::BoolLiteral { .. }
            | ExprKind::NullLiteral
            | ExprKind::Template { .. }
            | ExprKind::TaggedTemplate { .. }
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
            | ExprKind::MetaAccess { .. } => None,
        }
    }

    pub(super) fn is_index_member(&self, member: ExprId) -> bool {
        matches!(
            self.ast_arena.expr(member).kind,
            ExprKind::Member { computed: true, .. }
        ) && !self.m.desugar.keyed_members.contains(&member.index())
    }

    pub(super) fn wildcard_member(&mut self, object: ExprId, property: ExprId) -> Option<Arc<str>> {
        let ExprKind::Identifier { name } = &self.ast_arena.expr(object).kind else {
            return None;
        };
        let local = self.m.interner.resolve(*name);
        let member = Self::member_name(self.ast_arena, property, self.m.interner)?;
        let key = vn_core::well_known::wildcard_member_key(local, &member);
        if !self.m.globals.contains_key(key.as_str()) {
            return None;
        }
        matches!(self.resolve_name(local), Resolution::GlobalSlot(_)).then(|| Arc::from(key))
    }

    pub(super) fn named_call_target(
        &mut self,
        callee: ExprId,
    ) -> Option<(Option<vn_core::Atom>, Arc<str>)> {
        match &self.ast_arena.expr(callee).kind {
            ExprKind::Identifier { name } => {
                Some((Some(*name), Arc::from(self.m.interner.resolve(*name))))
            }
            ExprKind::Member {
                object,
                property,
                computed: false,
                optional: false,
            } => {
                let (object, property) = (*object, *property);
                self.wildcard_member(object, property)
                    .map(|key| (None, key))
            }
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
            | ExprKind::MetaAccess { .. } => None,
        }
    }

    pub(super) fn lower_member(
        &mut self,
        object: ExprId,
        property: ExprId,
        computed: bool,
        optional: bool,
        ty: BackendTy,
        span: Span,
    ) -> TirExpr {
        let place = std::mem::take(&mut self.place_target);
        if let Some(read) = self.inherited_read(object, property, computed, ty, span) {
            return read;
        }
        if !computed
            && !optional
            && !place
            && let Some(key) = self.wildcard_member(object, property)
        {
            return TirExpr {
                kind: TirExprKind::Var,
                ty,
                res: Resolution::GlobalSlot(self.m.globals[key.as_ref()]),
                span,
            };
        }
        if !computed
            && !optional
            && let Some(key) = self.namespace_member(object, property)
        {
            return TirExpr {
                kind: TirExprKind::Var,
                ty,
                res: Resolution::GlobalSlot(self.m.globals[&key]),
                span,
            };
        }
        if optional && !computed {
            let name = Self::member_name(self.ast_arena, property, self.m.interner)
                .unwrap_or_else(|| Arc::from("<member>"));
            let recv = self.lower_expr(object);
            let recv = self.pin(recv);
            let is_null = TirExpr {
                kind: TirExprKind::Unary {
                    op: vn_tir::TirUnOp::IsNull,
                    operand: Box::new(recv.clone()),
                },
                ty: BackendTy::Bool,
                res: Resolution::None,
                span,
            };
            let access = match self.extension_read(property, recv.clone(), ty, span) {
                Some(access) => access,
                None => self.field_access(recv, name, ty, span),
            };
            return self.null_or(is_null, access, span);
        }

        let obj = self.lower_expr(object);
        let obj = if optional && computed {
            self.pin(obj)
        } else {
            obj
        };

        if computed {
            if let ExprKind::Range {
                start,
                end,
                inclusive,
            } = &self.ast_arena.expr(property).kind
            {
                let (start, end, inclusive) = (*start, *end, *inclusive);
                let s = self.lower_expr(start);
                let mut e = self.lower_expr(end);
                if inclusive {
                    e = TirExpr {
                        kind: TirExprKind::Binary {
                            op: BinOp::Add,
                            lhs: Box::new(e),
                            rhs: Box::new(int_lit(1)),
                        },
                        ty: BackendTy::INT,
                        res: Resolution::None,
                        span,
                    };
                }
                let name: Arc<str> = Arc::from(vn_core::MemberKey::Slice.name());
                let res = match self
                    .core_class_name(obj.ty)
                    .and_then(|cls| self.m.core_ops.get(&(Arc::from(cls), Arc::clone(&name))))
                {
                    Some(&op_id) => Resolution::NativeOp(op_id),
                    None => self.by_name(Arc::clone(&name), obj.ty),
                };
                let slice = TirExpr {
                    kind: TirExprKind::MethodCall {
                        recv: Box::new(obj.clone()),
                        name,
                        args: vec![TirArg::Expr(s), TirArg::Expr(e)],
                    },
                    ty,
                    res,
                    span,
                };
                return self.guard_optional(optional, obj, slice, span);
            }

            let index = self.lower_expr(property);
            let node_ty = match obj.ty.non_nullable(self.tt) {
                BackendTy::Array(el) => self.tt.get(el),
                BackendTy::Map(_, val) => self.tt.get(val),
                BackendTy::Tuple(slots) => {
                    let literal = if let TirExprKind::IntLit(at) = index.kind {
                        usize::try_from(at).ok()
                    } else {
                        None
                    };
                    literal
                        .filter(|_| self.tt.contains_list(slots))
                        .and_then(|at| self.tt.get_list(slots).get(at).copied())
                        .unwrap_or(ty)
                }
                BackendTy::Unique(..)
                | BackendTy::Literal(_)
                | BackendTy::Num(_)
                | BackendTy::Bool
                | BackendTy::Char
                | BackendTy::Str
                | BackendTy::Bytes
                | BackendTy::Decimal
                | BackendTy::BigInt
                | BackendTy::Set(_)
                | BackendTy::Range(_)
                | BackendTy::Task(_)
                | BackendTy::Generator(_)
                | BackendTy::AsyncGenerator(_)
                | BackendTy::ClassObject(_)
                | BackendTy::TaskHandle(_)
                | BackendTy::Class(..)
                | BackendTy::Record(_)
                | BackendTy::Enum(..)
                | BackendTy::Fn(_)
                | BackendTy::Nullable(_)
                | BackendTy::Void
                | BackendTy::Never
                | BackendTy::Dynamic(_) => ty,
            };
            let node_ty = self.keyed_read_ty(obj.ty, node_ty);
            let present = TirExpr {
                ty: obj.ty.non_nullable(self.tt),
                ..obj.clone()
            };
            let read = TirExpr {
                kind: TirExprKind::Index {
                    object: Box::new(present),
                    index: Box::new(index),
                },
                ty: node_ty,
                res: Resolution::None,
                span,
            };
            return self.guard_optional(optional, obj, read, span);
        }

        let name = Self::member_name(self.ast_arena, property, self.m.interner)
            .unwrap_or_else(|| Arc::from("<member>"));

        if let Some(read) = self.extension_read(property, obj.clone(), ty, span) {
            return read;
        }

        if let Some((enum_id, tag)) = self.enum_variant_of(&obj, &name) {
            return TirExpr {
                kind: TirExprKind::MakeVariant { args: vec![] },
                ty: match ty.representation() {
                    BackendTy::Enum(id, _) if id == enum_id => ty.representation(),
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
                    | BackendTy::Generator(_)
                    | BackendTy::AsyncGenerator(_)
                    | BackendTy::Task(_)
                    | BackendTy::TaskHandle(_)
                    | BackendTy::Tuple(_)
                    | BackendTy::Class(..)
                    | BackendTy::Record(_)
                    | BackendTy::Enum(..)
                    | BackendTy::Fn(_)
                    | BackendTy::Nullable(_)
                    | BackendTy::Void
                    | BackendTy::Never
                    | BackendTy::Dynamic(_) => BackendTy::enumeration(enum_id),
                },
                res: Resolution::EnumVariant { enum_id, tag },
                span,
            };
        }

        if place {
            return self.field_place(obj, name, ty, span);
        }
        self.field_access(obj, name, ty, span)
    }

    fn extension_read(
        &mut self,
        property: ExprId,
        recv: TirExpr,
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        let at = self.ast_arena.expr(property).range.start.offset;
        let desugar = self.m.desugar;
        let kind = if let Some(func) = desugar.extension_members.get(&at) {
            let args = desugar
                .getter_type_args
                .get(&at)
                .cloned()
                .map(|received| vec![TirArg::Expr(self.type_args_of_chosen(received))])
                .unwrap_or_default();
            TirExprKind::ExtensionCall {
                func: func.clone(),
                recv: Box::new(recv),
                args,
            }
        } else {
            let func = desugar.extension_bound.get(&at)?.clone();
            return Some(self.bind_extension(property, func, recv, ty, span));
        };
        Some(TirExpr {
            kind,
            ty,
            res: Resolution::None,
            span,
        })
    }

    fn guard_optional(
        &mut self,
        optional: bool,
        recv: TirExpr,
        access: TirExpr,
        span: Span,
    ) -> TirExpr {
        if !optional {
            return access;
        }
        let is_null = TirExpr {
            kind: TirExprKind::Unary {
                op: vn_tir::TirUnOp::IsNull,
                operand: Box::new(recv),
            },
            ty: BackendTy::Bool,
            res: Resolution::None,
            span,
        };
        self.null_or(is_null, access, span)
    }

    fn inherited_read(
        &mut self,
        object: ExprId,
        property: ExprId,
        computed: bool,
        ty: BackendTy,
        span: Span,
    ) -> Option<TirExpr> {
        if computed || !matches!(self.ast_arena.expr(object).kind, ExprKind::Super) {
            return None;
        }
        let name = Self::member_name(self.ast_arena, property, self.m.interner)?;
        let at = self.ast_arena.expr(property).range.start.offset;
        if self.m.desugar.inherited_fields.contains(&at) {
            let this = self.this_var(span);
            return Some(self.field_access(this, name, ty, span));
        }
        if self.has_own_this() {
            if self.m.desugar.inherited_getters.contains(&at) {
                let getter = vn_core::AccessorKind::Get.key(&name);
                return Some(TirExpr {
                    kind: TirExprKind::SuperMethodCall {
                        name: Arc::from(getter),
                        args: Vec::new(),
                    },
                    ty,
                    res: Resolution::None,
                    span,
                });
            }
            return Some(TirExpr {
                kind: TirExprKind::SuperField { name },
                ty,
                res: Resolution::None,
                span,
            });
        }
        let accessor = self.m.desugar.inherited_getters.contains(&at);
        let member = self.inherited_member(&name, accessor, span)?;
        if !accessor {
            return Some(member);
        }
        Some(TirExpr {
            kind: TirExprKind::Call {
                callee: Box::new(member),
                args: vec![],
            },
            ty,
            res: Resolution::None,
            span,
        })
    }

    pub(super) fn is_class_ref(
        obj: &TirExpr,
        class_name: &Arc<str>,
        globals: &rustc_hash::FxHashMap<Arc<str>, u32>,
    ) -> bool {
        if !matches!(obj.kind, vn_tir::TirExprKind::Var) {
            return false;
        }
        let vn_tir::Resolution::GlobalSlot(slot) = obj.res else {
            return false;
        };
        globals.get(class_name).is_some_and(|s| *s == slot)
    }
}
