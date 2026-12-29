use super::context::FnEmitter;
use super::expr_assign::AssignValue;
use super::small_utils::assign_bin_op;
use std::sync::Arc;
use vn_core::ast::{operators::AssignOp, ExprId};
use vn_tir::{BackendTy, Resolution, Span, TirArg, TirExpr, TirExprKind, TirStmt};

#[derive(Clone, Copy)]
enum StaticOwner<'a> {
    Class(&'a vn_tir::ClassInfo),
    Enum(&'a vn_tir::EnumInfo),
}

impl StaticOwner<'_> {
    fn static_slot(&self, name: &str) -> Option<u16> {
        match self {
            StaticOwner::Class(ci) => ci.static_slot(name),
            StaticOwner::Enum(ei) => ei.static_slot(name),
        }
    }

    fn static_ty(&self, slot: u16) -> Option<BackendTy> {
        match self {
            StaticOwner::Class(ci) => ci.static_at(slot).map(|s| s.ty),
            StaticOwner::Enum(ei) => ei.static_at(slot).map(|s| s.ty),
        }
    }
}

impl<'a> FnEmitter<'a> {
    pub(super) fn lower_accessor_assign(
        &mut self,
        op: AssignOp,
        target: ExprId,
        value: AssignValue,
        span: Span,
    ) -> Option<TirExpr> {
        let vn_core::ast::ExprKind::Member {
            object,
            property,
            computed: false,
            optional: false,
        } = self.ast_arena.expr(target).kind
        else {
            return None;
        };
        if matches!(
            self.ast_arena.expr(object).kind,
            vn_core::ast::ExprKind::Super
        ) {
            return None;
        }
        let combine = assign_bin_op(op);
        let reads = combine != Ok(None);
        let name = Self::member_name(self.ast_arena, property, self.m.interner)?;
        let class_ty = self.expr_ty(object);
        let setter = vn_core::AccessorKind::Set.key(&name);
        let getter = vn_core::AccessorKind::Get.key(&name);
        let named_enum = if let vn_core::ast::ExprKind::Identifier { name } =
            &self.ast_arena.expr(object).kind
            && let Resolution::GlobalSlot(slot) = self.resolve_name(self.m.interner.resolve(*name))
        {
            self.m
                .enum_objects
                .get(&slot)
                .and_then(|id| self.m.enums.get(id.0 as usize))
        } else {
            None
        };
        let static_class = match class_ty.non_nullable(self.tt) {
            BackendTy::ClassObject(instance) => {
                if let BackendTy::Enum(id, _) = self.tt.get(instance) {
                    self.m.enums.get(id.0 as usize).map(StaticOwner::Enum)
                } else {
                    self.class_of(self.tt.get(instance)).map(StaticOwner::Class)
                }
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
            | BackendTy::Array(..)
            | BackendTy::Map(..)
            | BackendTy::Set(_)
            | BackendTy::Range(_)
            | BackendTy::GeneratorCursor(_)
            | BackendTy::AsyncGeneratorCursor(_)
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
            | BackendTy::Dynamic(_) => None,
        };
        let static_class = named_enum.map(StaticOwner::Enum).or(static_class);
        let (set_slot, get_slot, param, is_static) = if let Some(ci) = static_class {
            let set_slot = ci.static_slot(&setter)?;
            let get_slot = if reads {
                Some(ci.static_slot(&getter)?)
            } else {
                None
            };
            (set_slot, get_slot, self.expr_ty(target), true)
        } else {
            let ci = self.class_of(class_ty)?;
            if ci.field(&name).is_some() || ci.static_slot(&name).is_some() {
                return None;
            }
            let set_slot = ci.method_slot(&setter)?;
            let get_slot = if reads {
                Some(ci.method_slot(&getter)?)
            } else {
                None
            };
            let param = ci
                .method_at(set_slot)
                .and_then(|entry| self.tt.signature(entry.sig))
                .and_then(|sig| sig.params.first().copied())?;
            (set_slot, get_slot, param, false)
        };
        let obj = self.lower_expr(object);
        let source = value.source();
        let v = self.assign_value(value);
        let v = self.as_assigned(op, v, param);
        let obj = self.pin(obj);
        let static_callee = |slot: u16| {
            if is_static {
                static_class.and_then(|ci| ci.static_ty(slot))
            } else {
                None
            }
        };
        let read = get_slot.map(|slot| {
            self.accessor_call(
                obj.clone(),
                Arc::from(getter),
                slot,
                Vec::new(),
                param,
                static_callee(slot),
                span,
            )
        });
        let new = match (combine, read) {
            (Ok(Some(bop)), Some(read)) => self.combine(bop, read, v, param, source, span),
            (Err(()), Some(read)) => {
                let read = self.hoist(read);
                let applies = self.logical_assign_applies(op, read.clone(), span);
                let given = self.cast_to(v, param);
                let given = self.guard_dynamic(given, param);
                let call = self.accessor_call(
                    obj,
                    Arc::from(setter),
                    set_slot,
                    vec![TirArg::Expr(given)],
                    BackendTy::Void,
                    static_callee(set_slot),
                    span,
                );
                self.pending.push(TirStmt::If {
                    cond: applies,
                    then_body: vec![TirStmt::Expr(call)],
                    else_body: Vec::new(),
                });
                return Some(read);
            }
            (Ok(_) | Err(()), _) => v,
        };
        let new = self.guard_dynamic(new, param);
        let new = self.hoist(new);
        let call = self.accessor_call(
            obj,
            Arc::from(setter),
            set_slot,
            vec![TirArg::Expr(new.clone())],
            BackendTy::Void,
            static_callee(set_slot),
            span,
        );
        self.pending.push(TirStmt::Expr(call));
        Some(new)
    }

    pub(super) fn accessor_call(
        &self,
        recv: TirExpr,
        key: Arc<str>,
        slot: u16,
        args: Vec<TirArg>,
        ty: BackendTy,
        callee_ty: Option<BackendTy>,
        span: Span,
    ) -> TirExpr {
        if let Some(callee_ty) = callee_ty {
            let callee = TirExpr {
                kind: TirExprKind::Field {
                    object: Box::new(recv),
                    name: key,
                },
                ty: callee_ty,
                res: Resolution::StaticField(slot),
                span,
            };
            return TirExpr {
                kind: TirExprKind::Call {
                    callee: Box::new(callee),
                    args,
                },
                ty,
                res: Resolution::None,
                span,
            };
        }
        TirExpr {
            kind: TirExprKind::MethodCall {
                recv: Box::new(recv),
                name: key,
                args,
            },
            ty,
            res: Resolution::VtableSlot(slot),
            span,
        }
    }
}
