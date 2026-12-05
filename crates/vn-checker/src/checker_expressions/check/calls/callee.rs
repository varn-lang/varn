use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::source::SourceRange;
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl Checker<'_> {
    pub(in super::super) fn reject_nullable_callee(
        &mut self,
        rec: &mut Recorder,
        callee: ExprId,
        range: &SourceRange,
        bind: &BindResult,
    ) {
        let callee_ty = match self.optional_member_type(rec, callee, bind) {
            Some(member) => member,
            None => self.infer_type(rec, callee, bind),
        };
        if callee_ty.is_nullable(&self.ty_table) {
            self.emit(
                Diagnostic::error(
                    ErrorCode::PossibleNullDereference,
                    format!(
                        "object is possibly null: cannot call a value of nullable type '{}'",
                        callee_ty.display(&self.ty_table, &bind.interner)
                    ),
                )
                .with_range(*range),
            );
        }
    }

    fn optional_member_type(
        &mut self,
        rec: &mut Recorder,
        callee: ExprId,
        bind: &BindResult,
    ) -> Option<Type> {
        let ExprKind::Member {
            object,
            property,
            computed: false,
            optional: true,
        } = &self.ast_arena.expr(callee).kind
        else {
            return None;
        };
        let (object, property) = (*object, *property);
        let ExprKind::Identifier { name } = &self.ast_arena.expr(property).kind else {
            return None;
        };
        let name = bind.interner.resolve(*name);
        let receiver = self
            .infer_type(rec, object, bind)
            .non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        self.find_member_info(&receiver, name, bind)
            .map(|(member, _)| member)
    }

    pub(super) fn callee_is_value_binding(&self, callee: ExprId, bind: &BindResult) -> bool {
        use vn_sem::symbol::SymbolKind;
        let ExprKind::Identifier { name } = &self.ast_arena.expr(callee).kind else {
            return false;
        };
        let scope = bind.scopes.get(self.cursor.current_scope);
        scope.resolve(*name, &bind.scopes).is_some_and(|id| {
            matches!(
                bind.arena.get(id).kind,
                SymbolKind::Var | SymbolKind::Let | SymbolKind::Const | SymbolKind::Parameter
            )
        })
    }

    pub(super) fn is_callable(
        &mut self,
        kind: vn_sem::types::InternedTypeKind,
        bind: &BindResult,
    ) -> bool {
        use vn_sem::types::TypeContext;
        let (name, origin) = match kind {
            TypeKind::Fn(_)
            | TypeKind::Primitive(
                vn_core::LangPrimitive::Dynamic | vn_core::LangPrimitive::Error,
            ) => {
                return true;
            }
            TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin) => (name, origin),
            TypeKind::Primitive(_)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Intersection(_)
            | TypeKind::Tuple(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => return false,
        };
        let name = self.resolve_bind_atom(bind, name);
        let origin = origin.map(|o| self.resolve_bind_atom(bind, o));
        let view = vn_sem::bind::BindView::new(bind, self.resolver);
        match view.type_members(vn_sem::types::DeclKind::Class, &name, origin.as_deref()) {
            Some(members) => members
                .iter()
                .any(|m| m.name.as_ref() == vn_core::MemberKey::Callable.name()),
            None => {
                let origin_modules: Vec<String> = origin.iter().map(|o| o.to_string()).collect();
                let interface = bind
                    .members_local(vn_sem::types::DeclKind::Interface, &name)
                    .cloned()
                    .or_else(|| {
                        self.resolver
                            .find_bind_for_type(&name, &origin_modules)
                            .and_then(|b| {
                                b.members_local(vn_sem::types::DeclKind::Interface, &name)
                                    .cloned()
                            })
                    });
                interface.is_none_or(|members| {
                    members
                        .iter()
                        .any(|m| m.name.as_ref() == vn_core::MemberKey::Callable.name())
                })
            }
        }
    }
}
