use crate::checker::places::Place;
use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::{BinOp, TypeKind, TypeLiteral};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn narrow_literal_comparison(
        &mut self,
        rec: &mut Recorder,
        left: ExprId,
        right: ExprId,
        op: BinOp,
        bind: &BindResult,
        is_true_branch: bool,
        out: &mut Vec<(Place, Type)>,
    ) {
        if op != BinOp::Eq && op != BinOp::Ne {
            return;
        }
        let equal = (op == BinOp::Eq) == is_true_branch;
        if let Some(literal) = self.literal_of(right, bind) {
            self.narrow_to_literal(rec, left, literal, equal, bind, out);
        } else if let Some(literal) = self.literal_of(left, bind) {
            self.narrow_to_literal(rec, right, literal, equal, bind, out);
        }
    }

    pub(crate) fn literal_of(&mut self, expr: ExprId, bind: &BindResult) -> Option<Type> {
        let arena = self.ast_arena;
        let kind = &arena.expr(expr).kind;
        let literal = if let ExprKind::StrLiteral { value } = kind {
            TypeLiteral::Str(bind.interner.get(value)?)
        } else if let ExprKind::BoolLiteral { value } = kind {
            TypeLiteral::Bool(*value)
        } else if let ExprKind::CharLiteral { value } = kind {
            TypeLiteral::Char(*value)
        } else {
            let value = vn_sem::types::numeric_literal::const_int_value(arena, expr)?;
            TypeLiteral::Int(i64::try_from(value).ok()?)
        };
        let table = std::sync::Arc::make_mut(&mut self.ty_table);
        Some(Type::resolved(table.intern(TypeKind::Literal(literal))))
    }

    pub(crate) fn narrow_to_literal(
        &mut self,
        rec: &mut Recorder,
        subject: ExprId,
        literal: Type,
        equal: bool,
        bind: &BindResult,
        out: &mut Vec<(Place, Type)>,
    ) {
        if let Some(place) = self.place_of(rec, subject, bind) {
            let held = self.infer_type(rec, subject, bind);
            if let Some(narrowed) = self.keep_members(held, |checker, member| {
                checker.literal_keeps(member, literal, equal)
            }) {
                out.push((place, narrowed));
            }
        }
        let arena = self.ast_arena;
        let ExprKind::Member {
            object, property, ..
        } = &arena.expr(subject).kind
        else {
            return;
        };
        let (object, property) = (*object, *property);
        if self.is_index_access(rec, subject, bind) {
            return;
        }
        let Some(field) = self.property_name(property, bind) else {
            return;
        };
        let field = field.as_str();
        let Some(place) = self.place_of(rec, object, bind) else {
            return;
        };
        let held = self.infer_type(rec, object, bind);
        if let Some(narrowed) = self.keep_members(held, |checker, member| {
            checker
                .find_member_info(&member, field, bind)
                .is_none_or(|(ty, _)| checker.literal_keeps(ty, literal, equal))
        }) {
            out.push((place, narrowed));
        }
    }

    fn literal_keeps(&mut self, ty: Type, literal: Type, equal: bool) -> bool {
        if let TypeKind::Union(list) = self.ty_table.get(ty.0) {
            let members: Vec<Type> = self
                .ty_table
                .get_list(list)
                .iter()
                .map(|id| Type::resolved(*id))
                .collect();
            return members
                .into_iter()
                .any(|member| self.literal_keeps(member, literal, equal));
        }
        if !equal {
            return ty != literal;
        }
        let (TypeKind::Literal(wanted), held) =
            (self.ty_table.get(literal.0), self.ty_table.get(ty.0))
        else {
            return true;
        };
        if let TypeKind::Literal(_) = held {
            return ty == literal;
        }
        if let TypeKind::Primitive(primitive) = held {
            return primitive == wanted.base() || ty.is_dynamic();
        }
        true
    }

    fn keep_members(
        &mut self,
        held: Type,
        mut keeps: impl FnMut(&mut Self, Type) -> bool,
    ) -> Option<Type> {
        let TypeKind::Union(list) = self.ty_table.get(held.0) else {
            return None;
        };
        let members: Vec<Type> = self
            .ty_table
            .get_list(list)
            .iter()
            .map(|id| Type::resolved(*id))
            .collect();
        let total = members.len();
        let mut kept = Vec::with_capacity(total);
        for member in members {
            if keeps(self, member) {
                kept.push(member);
            }
        }
        if kept.is_empty() || kept.len() == total {
            return None;
        }
        if kept.len() == 1 {
            return kept.pop();
        }
        Some(Type::union(
            kept,
            &mut *std::sync::Arc::make_mut(&mut self.ty_table),
        ))
    }
}
