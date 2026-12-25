use super::Checker;
use vn_core::ast::ClassMember;
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::{ClassMemberInfo, ClassMemberKind};
mod heritage;
mod implements;
mod members;

impl<'r> Checker<'r> {
    pub(super) fn check_field_override_type(
        &mut self,
        class: &str,
        member: &str,
        superclass_members: &[ClassMemberInfo],
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        let is_field = |m: &ClassMemberInfo| {
            m.name.as_ref() == member
                && !m.is_static
                && matches!(
                    m.kind,
                    ClassMemberKind::Property | ClassMemberKind::Variable
                )
        };
        let Some(inherited) = superclass_members
            .iter()
            .find(|m| is_field(m))
            .map(|m| m.ty)
        else {
            return;
        };
        let Some(own) = bind
            .get_class_entry(class)
            .and_then(|entry| entry.members.iter().find(|m| is_field(m)).map(|m| m.ty))
        else {
            return;
        };
        if self.lineage_is_generic(class, bind) || inherited.is_error() || own.is_error() {
            return;
        }
        if own == inherited {
            return;
        }
        let shown = inherited.display(&self.ty_table, &bind.interner);
        self.emit(
            Diagnostic::error(
                ErrorCode::IncompatibleOverride,
                format!(
                    "field '{member}' must keep the type '{shown}' of the inherited field: a field has one slot and its type cannot change"
                ),
            )
            .with_range(range),
        );
    }

    pub(super) fn check_override_signature(
        &mut self,
        class: &str,
        member: &str,
        superclass_members: &[ClassMemberInfo],
        range: vn_core::SourceRange,
        bind: &BindResult,
    ) {
        let is_method = |m: &ClassMemberInfo| {
            m.name.as_ref() == member && m.kind == ClassMemberKind::Method && !m.is_static
        };
        let Some(inherited) = superclass_members
            .iter()
            .find(|m| is_method(m))
            .map(|m| m.ty)
        else {
            return;
        };
        let Some(own) = bind
            .get_class_entry(class)
            .and_then(|entry| entry.members.iter().find(|m| is_method(m)).map(|m| m.ty))
        else {
            return;
        };
        let inherited = match self.substitute_chain(class, inherited, bind) {
            Some((ty, true)) => ty,
            Some((_, false)) | None => {
                if self.lineage_is_generic(class, bind) {
                    return;
                }
                inherited
            }
        };
        let inherited_this = matches!(
            self.ty_table.get(inherited.0),
            vn_core::TypeKind::Fn(id)
                if self.ty_table.get_function(id).return_type == vn_sem::types::Type::This.0
        );
        let own = if inherited_this {
            own
        } else {
            let instance = vn_sem::types::Type::named_with_origin(
                class.to_string(),
                Some(bind.source_file.clone()),
                std::sync::Arc::make_mut(&mut self.ty_table),
            );
            self.bound_to_receiver(own, instance)
        };
        let by_position = (
            self.by_type_param_position(inherited),
            self.by_type_param_position(own),
        );
        if self.types_compatible_cached(&by_position.0, &by_position.1, Some(bind)) {
            return;
        }
        let own_s = own.display(&self.ty_table, &bind.interner);
        let inherited_s = inherited.display(&self.ty_table, &bind.interner);
        self.emit(
            Diagnostic::error(
                ErrorCode::IncompatibleOverride,
                format!(
                    "member '{member}' is '{own_s}', which cannot stand in for the '{inherited_s}' it overrides"
                ),
            )
            .with_range(range),
        );
    }

    fn by_type_param_position(&mut self, ty: vn_sem::types::Type) -> vn_sem::types::Type {
        let vn_core::TypeKind::Fn(id) = self.ty_table.get(ty.0) else {
            return ty;
        };
        let declared = self.ty_table.get_function(id).type_params.clone();
        if declared.is_empty() {
            return ty;
        }
        let table = std::sync::Arc::make_mut(&mut self.ty_table);
        let mapping: rustc_hash::FxHashMap<vn_core::Atom, vn_sem::types::Type> = declared
            .iter()
            .enumerate()
            .map(|(at, name)| {
                let slot = vn_sem::types::Type::named(format!("<type parameter {at}>"), table);
                (vn_core::Atom::of(name), slot)
            })
            .collect();
        ty.instantiate_signature(&mapping, table)
    }

    fn substitute_chain(
        &mut self,
        class: &str,
        inherited: vn_sem::types::Type,
        bind: &BindResult,
    ) -> Option<(vn_sem::types::Type, bool)> {
        use crate::checker_expressions::members::member_util::generic_mapping;
        let mut chain: Vec<vn_sem::bind::ClassParent> = Vec::new();
        let mut level = class.to_owned();
        for _ in 0..64 {
            let Some(parent) = bind.class_parents.get(level.as_str()) else {
                break;
            };
            if parent.origin.is_some() {
                return None;
            }
            chain.push(parent.clone());
            level = parent.name.to_string();
        }
        let mut current = inherited;
        let mut engaged = false;
        for parent in chain.iter().rev() {
            let mapping = generic_mapping(
                self.resolver,
                &parent.name,
                &parent.args,
                parent.origin.as_ref(),
                bind,
            );
            if mapping.is_empty() {
                continue;
            }
            engaged = true;
            let table = std::sync::Arc::make_mut(&mut self.ty_table);
            current = current.map_generics(&mapping, table);
        }
        Some((current, engaged))
    }
}
