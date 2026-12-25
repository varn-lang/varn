use super::super::recorder::Recorder;
use super::*;
use vn_core::ast::{ExprId, ExprKind, TypeNode};
use vn_core::{SourceRange, TypeKind};
use vn_sem::symbol::SymbolKind;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(in super::super) fn check_parent(
        &mut self,
        rec: &mut Recorder,
        clause: ExprId,
        bind: &BindResult,
    ) {
        let held = self.infer_type(rec, clause, bind);
        if held.is_error() || self.names_only_a_type(rec, clause, bind) {
            return;
        }
        let range = self.ast_arena.expr(clause).range;
        if !self.names_a_class(rec, clause, bind) {
            return self.reject_heritage(
                "'extends' takes the name of a class, and this is not one".to_owned(),
                range,
            );
        }
        let parent = held.builtin_arg(0, &self.ty_table);
        if self.is_represented_by_the_language(&parent) {
            return self.reject_builtin_heritage(&parent, range, bind);
        }
        if self.is_struct_type(&parent, bind) {
            let name = parent.display(&self.ty_table, &bind.interner).to_string();
            self.reject_heritage(
                format!("'{name}' is a struct, a value with no descendants: hold one in a field"),
                range,
            );
        }
    }

    pub(in super::super) fn check_builtin_contracts(
        &mut self,
        clauses: &[TypeNode],
        bind: &BindResult,
    ) {
        for clause in clauses {
            let contract = self.resolve_type_node_cached(clause, bind);
            if self.is_represented_by_the_language(&contract) {
                self.reject_builtin_heritage(&contract, *clause.range(), bind);
            }
        }
    }

    fn names_a_class(&mut self, rec: &mut Recorder, clause: ExprId, bind: &BindResult) -> bool {
        let node = self.ast_arena.expr(clause);
        if let ExprKind::Identifier { name } = node.kind {
            return bind
                .scopes
                .get(self.cursor.current_scope)
                .resolve(name, &bind.scopes)
                .is_some_and(|id| bind.arena.get(id).kind == SymbolKind::Class);
        }
        let ExprKind::Member { object, .. } = node.kind else {
            return false;
        };
        let held = self.infer_type(rec, clause, bind);
        self.denotes_namespace(rec, object, bind)
            && held.builtin_of(&self.ty_table) == Some(vn_core::BuiltinType::Class)
    }

    fn is_represented_by_the_language(&self, ty: &Type) -> bool {
        match self.ty_table.get(ty.0) {
            TypeKind::Generic(name, _, origin) | TypeKind::Named(name, origin) => {
                vn_core::is_lang_type(name, origin)
            }
            TypeKind::Array(_) | TypeKind::Tuple(_) | TypeKind::Primitive(_) => !ty.is_error(),
            TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Union(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => false,
        }
    }

    fn reject_builtin_heritage(&mut self, ty: &Type, range: SourceRange, bind: &BindResult) {
        let name = ty.display(&self.ty_table, &bind.interner).to_string();
        self.reject_heritage(
            format!(
                "'{name}' is built into the language and has no descendants: \
                 hold one in a field, or add methods to it with an `extension`"
            ),
            range,
        );
    }

    fn reject_heritage(&mut self, message: String, range: SourceRange) {
        self.emit(Diagnostic::error(ErrorCode::InvalidHeritage, message).with_range(range));
    }
}
