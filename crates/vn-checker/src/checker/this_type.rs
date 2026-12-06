use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{ExprId, ExprKind, InterfaceMember, TypeNode};
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(crate) fn reject_this_type(&mut self, node: &TypeNode) {
        self.emit(
            Diagnostic::error(
                ErrorCode::InvalidTypeAnnotation,
                "'this' is a type only as the whole return type of an instance method",
            )
            .with_range(node.range),
        );
    }

    pub(crate) fn check_interface_this(&mut self, body: &[InterfaceMember]) {
        for member in body {
            let (annotated, params): (Option<&TypeNode>, &[vn_core::ast::Param]) = match member {
                InterfaceMember::Property { type_ann, .. } => (Some(type_ann), &[]),
                InterfaceMember::Method { params, .. }
                | InterfaceMember::Callable { params, .. } => (None, params),
            };
            let annotations = params.iter().filter_map(|p| p.type_ann.as_ref());
            for node in annotated.into_iter().chain(annotations) {
                if matches!(node.kind, TypeKind::This) {
                    self.reject_this_type(node);
                }
            }
        }
    }

    pub(crate) fn bound_to_receiver(&mut self, member: Type, receiver: Type) -> Type {
        let TypeKind::Fn(id) = self.ty_table.get(member.0) else {
            return member;
        };
        let mut function = self.ty_table.get_function(id).clone();
        if !matches!(self.ty_table.get(function.return_type), TypeKind::This) {
            return member;
        }
        let table = std::sync::Arc::make_mut(&mut self.ty_table);
        function.return_type = receiver.non_nullified(table).0;
        let id = table.intern_function(function);
        Type::resolved(table.intern(TypeKind::Fn(id)))
    }

    pub(crate) fn is_receiver_value(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        bind: &BindResult,
    ) -> bool {
        let arena = self.ast_arena;
        let kind = &arena.expr(expr).kind;
        if let ExprKind::This = kind {
            return true;
        }
        if let ExprKind::Paren { expression } = kind {
            return self.is_receiver_value(rec, *expression, bind);
        }
        if let ExprKind::Conditional {
            consequent,
            alternate,
            ..
        } = kind
        {
            let (consequent, alternate) = (*consequent, *alternate);
            return self.is_receiver_value(rec, consequent, bind)
                && self.is_receiver_value(rec, alternate, bind);
        }
        let ExprKind::Call {
            callee,
            optional: false,
            ..
        } = kind
        else {
            return false;
        };
        let ExprKind::Member {
            object,
            property,
            computed: false,
            optional: false,
            ..
        } = &arena.expr(*callee).kind
        else {
            return false;
        };
        let (object, property) = (*object, *property);
        let ExprKind::Identifier { name } = &arena.expr(property).kind else {
            return false;
        };
        let through_super = matches!(arena.expr(object).kind, ExprKind::Super);
        if !through_super && !self.is_receiver_value(rec, object, bind) {
            return false;
        }
        let owner = self.infer_type(rec, object, bind);
        let Some((member, _)) =
            self.find_declared_member(&owner, bind.interner.resolve(*name), bind)
        else {
            return false;
        };
        let TypeKind::Fn(id) = self.ty_table.get(member.0) else {
            return false;
        };
        matches!(
            self.ty_table
                .get(self.ty_table.get_function(id).return_type),
            TypeKind::This
        )
    }
}
