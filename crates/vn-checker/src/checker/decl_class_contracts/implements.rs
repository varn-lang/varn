use super::*;

impl<'r> Checker<'r> {
    pub(in super::super) fn check_implements(
        &mut self,
        id: Option<vn_core::Atom>,
        implements: &[vn_core::ast::TypeNode],
        has_type_params: bool,
        kind: &str,
        bind: &BindResult,
    ) {
        let Some(id) = id else {
            return;
        };
        if implements.is_empty() || has_type_params {
            return;
        }
        let class = bind.interner.resolve(id);
        let Some(instance) = bind
            .scopes
            .get(self.cursor.current_scope)
            .resolve(id, &bind.scopes)
            .and_then(|sid| bind.arena.get(sid).ty)
        else {
            return;
        };
        for promised in implements {
            let contract = self.resolve_type_node_cached(promised, bind);
            let satisfied = contract.is_error()
                || match self.class_contract_satisfied(&contract, &instance, bind) {
                    Some(verdict) => verdict,
                    None => self.types_compatible_cached(&contract, &instance, Some(bind)),
                };
            if satisfied {
                continue;
            }
            let contract_s = contract.display(&self.ty_table, &bind.interner);
            self.emit(
                Diagnostic::error(
                    ErrorCode::InterfaceNotSatisfied,
                    format!("{kind} '{class}' declares that it implements '{contract_s}' but does not satisfy it"),
                )
                .with_range(*promised.range()),
            );
        }
    }

    pub(super) fn class_contract_satisfied(
        &mut self,
        contract: &vn_sem::types::Type,
        instance: &vn_sem::types::Type,
        bind: &BindResult,
    ) -> Option<bool> {
        use crate::checker_expressions::members::member_util::generic_mapping;
        use vn_sem::bind::BindView;
        use vn_sem::types::TypeContext;
        let vn_core::TypeKind::Generic(name_atom, args_list, origin_atom) =
            self.ty_table.get(contract.0)
        else {
            return None;
        };
        let name = self.resolve_bind_atom(bind, name_atom);
        let origin = origin_atom.map(|o| self.resolve_bind_atom(bind, o));
        if origin
            .as_deref()
            .is_some_and(|o| o != bind.source_file.as_ref())
        {
            return None;
        }
        let view = BindView::new(bind, self.resolver);
        let members =
            view.type_members(vn_sem::types::DeclKind::Class, &name, origin.as_deref())?;
        let args: Vec<vn_sem::types::Type> = self
            .ty_table
            .get_list(args_list)
            .iter()
            .map(|id| vn_sem::types::Type::resolved(*id))
            .collect();
        let mapping = generic_mapping(self.resolver, &name, &args, origin.as_ref(), bind);
        if mapping.is_empty() {
            return None;
        }
        let table = std::sync::Arc::make_mut(&mut self.ty_table);
        let object_members: Vec<_> = members
            .iter()
            .filter(|cm| {
                !cm.is_static
                    && matches!(
                        cm.kind,
                        ClassMemberKind::Method
                            | ClassMemberKind::Function
                            | ClassMemberKind::Property
                            | ClassMemberKind::Variable
                            | ClassMemberKind::Getter
                            | ClassMemberKind::Setter
                    )
            })
            .map(|cm| cm.as_object_member(table).map_generics(&mapping, table))
            .collect();
        let object = vn_sem::types::Type::interface(object_members, table);
        Some(self.types_compatible_cached(&object, instance, Some(bind)))
    }

    pub(super) fn lineage_is_generic(&self, class: &str, bind: &BindResult) -> bool {
        use crate::checker_expressions::members::member_util::class_type_params;
        let mut name = class.to_owned();
        let mut origin = None;
        for _ in 0..64 {
            if !class_type_params(self.resolver, &name, origin.as_ref(), bind).is_empty() {
                return true;
            }
            match bind.class_parents.get(name.as_str()) {
                Some(parent) => {
                    origin = parent.origin.clone();
                    name = parent.name.to_string();
                }
                None => return false,
            }
        }
        true
    }
}
