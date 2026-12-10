use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use crate::checker_expressions::members::member_util::generic_mapping;
use vn_core::ast::{Arg, ExprKind, StmtId, StmtKind};
use vn_core::source::SourceRange;
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::{BindResult, TypeContext};
use vn_sem::types::ClassMemberKind;

impl<'r> Checker<'r> {
    pub(in super::super) fn check_super_call(
        &mut self,
        rec: &mut Recorder,
        args: &[Arg],
        range: &SourceRange,
        call_id: vn_core::ast::AstId,
        bind: &BindResult,
    ) {
        use crate::checker_expressions::members::member_util::class_type_params;
        let Some(parent) = self
            .cursor
            .current_class
            .as_ref()
            .and_then(|class| bind.class_parents.get(class.as_ref()))
        else {
            return;
        };
        let parent_constructor_is_private = vn_sem::bind::BindView::new(bind, self.resolver)
            .type_members(
                vn_sem::types::DeclKind::Class,
                &parent.name,
                parent.origin.as_deref(),
            )
            .is_some_and(|members| {
                members.iter().any(|m| {
                    m.kind == ClassMemberKind::Constructor
                        && m.visibility == Some(vn_core::ast::Visibility::Private)
                })
            });
        if parent_constructor_is_private {
            self.emit(
                Diagnostic::error(
                    ErrorCode::PrivateMemberAccess,
                    format!(
                        "the constructor of '{}' is private: only its own class can build it, so it cannot be extended",
                        parent.name
                    ),
                )
                .with_range(*range),
            );
        }
        if parent.args.is_empty()
            && !class_type_params(self.resolver, &parent.name, parent.origin.as_ref(), bind)
                .is_empty()
        {
            return;
        }
        let declared = vn_sem::bind::BindView::new(bind, self.resolver)
            .type_members(
                vn_sem::types::DeclKind::Class,
                &parent.name,
                parent.origin.as_deref(),
            )
            .and_then(|members| {
                members
                    .iter()
                    .find(|m| m.kind == ClassMemberKind::Constructor)
                    .map(|m| m.ty)
            })
            .filter(|ty| matches!(self.ty_table.get(ty.0), TypeKind::Fn(_)));
        let constructor = match declared {
            Some(ty) => ty,
            None => {
                let owner = match parent.origin.as_deref() {
                    Some(origin) => {
                        let Some(found) = self
                            .resolver
                            .module_bind(origin)
                            .or_else(|| self.resolver.stdlib_bind(origin))
                        else {
                            return;
                        };
                        crate::checker::foreign_classes::OwnerRef::Foreign(found)
                    }
                    None => crate::checker::foreign_classes::OwnerRef::Current(bind),
                };
                self.effective_ctor_ty(&parent.name, owner)
            }
        };
        let mapping = generic_mapping(
            self.resolver,
            &parent.name,
            &parent.args,
            parent.origin.as_ref(),
            bind,
        );
        let ty = constructor.map_generics(&mapping, std::sync::Arc::make_mut(&mut self.ty_table));
        let params = match self.ty_table.get(ty.0) {
            TypeKind::Fn(fid) => self.ty_table.get_function(fid).params.clone(),
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Named(..)
            | TypeKind::Generic(..)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => Vec::new(),
        };
        self.check_call_args_with_context(rec, args, &params, bind);
        self.validate_call_arguments(rec, args, &params, range, call_id, bind);
    }

    pub(crate) fn require_super_call(&mut self, body: StmtId, bind: &BindResult) {
        let Some(class) = self.cursor.current_class.clone() else {
            return;
        };
        if !bind.class_parents.contains_key(class.as_ref()) {
            return;
        }
        let arena = self.ast_arena;
        let calls_super = |stmt: &StmtId| {
            let StmtKind::Expr { expression } = &arena.stmt(*stmt).kind else {
                return false;
            };
            let ExprKind::Call { callee, .. } = &arena.expr(*expression).kind else {
                return false;
            };
            matches!(arena.expr(*callee).kind, ExprKind::Super)
        };
        let StmtKind::Block { stmts } = &arena.stmt(body).kind else {
            return;
        };
        if let Some(at) = stmts.iter().position(calls_super) {
            if let Some(range) = self.first_receiver_use(&stmts[..at]) {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::ThisBeforeSuper,
                        "`this` and `super` are not available before `super(...)` has built the parent: call it first",
                    )
                    .with_range(range),
                );
            }
            return;
        }
        self.emit(
            Diagnostic::error(
                ErrorCode::ConstructorNotCalled,
                format!("the constructor of '{class}' must call 'super(...)': its parent is never built otherwise"),
            )
            .with_range(arena.stmt(body).range),
        );
    }
}
