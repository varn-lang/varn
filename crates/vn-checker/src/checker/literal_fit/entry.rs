use super::super::recorder::Recorder;
use super::super::Checker;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::TypeKind;
use vn_sem::bind::BindResult;
use vn_sem::bind::BindView;
use vn_sem::types::Type;
use vn_sem::types::{ClassMemberInfo, ClassMemberKind, DeclKind, TypeContext};

use super::MAX_DEPTH;
impl Checker<'_> {
    pub(crate) fn value_fits(
        &mut self,
        rec: &mut Recorder,
        target: &Type,
        given: &Type,
        expr: Option<ExprId>,
        bind: Option<&BindResult>,
    ) -> bool {
        if self.value_assignable_to(target, given, expr, bind) {
            if let Some(expr) = expr {
                self.record_literal_adoption(rec, target, expr);
            }
            return true;
        }
        match (expr, bind) {
            (Some(expr), Some(bind)) => {
                self.literal_fits(rec, target, expr, bind, 0)
                    || self.variant_fits(rec, target, expr, bind, 0)
            }
            (Some(_), None) | (None, _) => false,
        }
    }

    pub(crate) fn settle_against_expected(
        &mut self,
        rec: &mut Recorder,
        expected: Option<Type>,
        branch: ExprId,
        given: Type,
        bind: &BindResult,
    ) -> Type {
        match expected {
            Some(expected)
                if !expected.is_error()
                    && !given.is_error()
                    && given != expected
                    && self.value_fits(rec, &expected, &given, Some(branch), Some(bind)) =>
            {
                expected
            }
            Some(_) | None => given,
        }
    }

    pub(crate) fn settle_literal_siblings(
        &mut self,
        rec: &mut Recorder,
        parts: &mut [(ExprId, Type)],
    ) {
        use vn_sem::types::numeric_literal::literal_operand_class;
        let is_literal = |arena, expr| {
            let mut nodes = Vec::new();
            vn_sem::types::numeric_literal::const_int_literal(arena, expr, &mut nodes).is_some()
                || vn_sem::types::numeric_literal::const_float_literal(arena, expr, &mut nodes)
                    .is_some()
        };
        let mut typed = parts
            .iter()
            .filter(|(expr, ty)| ty.num_kind().is_some() && !is_literal(self.ast_arena, *expr))
            .map(|(_, ty)| *ty);
        let Some(width) = typed.next() else {
            return;
        };
        if typed.any(|other| other != width) {
            return;
        }
        for (expr, ty) in parts.iter_mut() {
            if *ty != width
                && literal_operand_class(self.ast_arena, *expr, &width, &self.ty_table)
                    == Some(width)
            {
                self.record_literal_adoption(rec, &width, *expr);
                *ty = width;
            }
        }
    }

    pub(crate) fn is_struct_type(&mut self, ty: &Type, bind: &BindResult) -> bool {
        vn_sem::types::is_struct(
            ty,
            std::sync::Arc::make_mut(&mut self.ty_table),
            bind,
            self.resolver,
        )
    }

    pub(super) fn struct_fields(&mut self, ty: &Type, bind: &BindResult) -> Vec<ClassMemberInfo> {
        let (TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin)) =
            self.ty_table.get(ty.0)
        else {
            unreachable!("a struct type is nominal")
        };
        let name = self.ty_table.names().resolve(name);
        let origin = origin.and_then(|o| self.ty_table.names().try_resolve(o));
        BindView::new(bind, self.resolver)
            .at(self.cursor.current_scope)
            .type_members(DeclKind::Class, name, origin)
            .map(|members| {
                members
                    .into_iter()
                    .filter(|m| m.kind == ClassMemberKind::Property && !m.is_static)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn record_literal_adoption(
        &mut self,
        rec: &mut Recorder,
        target: &Type,
        expr: ExprId,
    ) {
        use vn_sem::types::numeric_literal::{
            const_float_literal, const_int_literal, float_literal_adoption, int_literal_adoption,
        };
        let mut nodes = Vec::new();
        let adopted = if let Some(value) = const_int_literal(self.ast_arena, expr, &mut nodes) {
            int_literal_adoption(target, value, &self.ty_table)
        } else {
            nodes.clear();
            const_float_literal(self.ast_arena, expr, &mut nodes)
                .and_then(|value| float_literal_adoption(target, value, &self.ty_table))
        };
        let Some(adopted) = adopted else {
            return;
        };
        for node in nodes {
            rec.adopt_literal(node.index(), adopted);
        }
    }

    pub(crate) fn literal_fits(
        &mut self,
        rec: &mut Recorder,
        target: &Type,
        expr: ExprId,
        bind: &BindResult,
        depth: u8,
    ) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let arena = self.ast_arena;
        let literal = match &arena.expr(expr).kind {
            ExprKind::Paren { expression } => {
                return self.literal_fits(rec, target, *expression, bind, depth + 1)
            }
            ExprKind::Array { .. } | ExprKind::Object { .. } => expr,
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
            | ExprKind::Identifier { .. }
            | ExprKind::Missing
            | ExprKind::This
            | ExprKind::ImportMeta(_)
            | ExprKind::Super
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
            | ExprKind::MetaAccess { .. } => return false,
        };
        let shapes = self.shapes_of(target, bind);
        shapes
            .into_iter()
            .any(|shape| self.literal_fits_shape(rec, &shape, literal, bind, depth))
    }
}
