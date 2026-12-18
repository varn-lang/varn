use super::context::FnEmitter;
use super::small_utils::int_lit;
use std::sync::Arc;
use vn_core::ast::{AstArena, ExprId, ExprKind};
use vn_core::AtomInterner;
use vn_core::BinOp;
use vn_tir::{BackendTy, Resolution, Span, TirArg, TirExpr, TirExprKind};
mod reads;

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
