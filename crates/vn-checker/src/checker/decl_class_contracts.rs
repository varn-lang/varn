use super::Checker;
use vn_core::ast::ClassMember;
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::{ClassMemberInfo, ClassMemberKind};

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

    pub(super) fn check_abstract_members(
        &mut self,
        c: &vn_core::ast::ClassDecl,
        superclass_members: &[ClassMemberInfo],
        bind: &BindResult,
    ) {
        let Some(id) = c.id else {
            return;
        };
        if c.modifiers.is_abstract {
            return;
        }
        let class = bind.interner.resolve(id);
        let mut settled: Vec<std::sync::Arc<str>> = c
            .body
            .iter()
            .filter_map(|member| match member {
                ClassMember::Method { key, .. }
                | ClassMember::Getter { key, .. }
                | ClassMember::Setter { key, .. }
                | ClassMember::Property { key, .. } => {
                    Some(std::sync::Arc::from(bind.interner.resolve(*key)))
                }
                ClassMember::Constructor { .. } | ClassMember::Field { .. } => None,
            })
            .collect();
        for inherited in superclass_members {
            if settled.contains(&inherited.name) {
                continue;
            }
            settled.push(inherited.name.clone());
            if !inherited.is_abstract {
                continue;
            }
            self.emit(
                Diagnostic::error(
                    ErrorCode::AbstractMethodNotImplemented,
                    format!(
                        "class '{class}' does not implement the abstract member '{}'",
                        inherited.name
                    ),
                )
                .with_range(c.range),
            );
        }
    }

    pub(super) fn check_struct_constructor(
        &mut self,
        c: &vn_core::ast::ClassDecl,
        bind: &BindResult,
    ) {
        if !c.is_struct {
            return;
        }
        let Some((params, range)) = c.body.iter().find_map(|member| match member {
            ClassMember::Constructor { params, range, .. } => Some((params, range)),
            ClassMember::Field { .. }
            | ClassMember::Method { .. }
            | ClassMember::Property { .. }
            | ClassMember::Getter { .. }
            | ClassMember::Setter { .. } => None,
        }) else {
            return;
        };
        let fields: Vec<_> = c
            .body
            .iter()
            .filter_map(|member| match member {
                ClassMember::Field { key, type_ann, .. } => Some((*key, type_ann)),
                ClassMember::Constructor { .. }
                | ClassMember::Method { .. }
                | ClassMember::Property { .. }
                | ClassMember::Getter { .. }
                | ClassMember::Setter { .. } => None,
            })
            .collect();
        let matches_fields = params.len() == fields.len()
            && params.iter().zip(&fields).all(|(param, (key, field_ty))| {
                let vn_core::ast::Pattern::Identifier { name, .. } = &param.pattern else {
                    return false;
                };
                *name == *key
                    && !param.is_rest
                    && !param.is_optional
                    && param.default.is_none()
                    && param.type_ann.as_ref().is_some_and(|ann| {
                        self.resolve_type_node_cached(ann, bind)
                            == self.resolve_type_node_cached(field_ty, bind)
                    })
            });
        if matches_fields {
            return;
        }
        let signature = fields
            .iter()
            .map(|(key, field_ty)| {
                let ty = self.resolve_type_node_cached(field_ty, bind);
                format!(
                    "{}: {}",
                    bind.interner.resolve(*key),
                    ty.display(&self.ty_table, &bind.interner)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        self.emit(
            Diagnostic::error(
                ErrorCode::InvalidConstructor,
                "the constructor of a struct takes its fields, in order and with their types: `with` and field updates call it to build the new value",
            )
            .with_range(*range)
            .with_suggestion(vn_core::Suggestion::new(format!(
                "write `constructor({signature})`"
            ))),
        );
    }

    pub(super) fn check_member_names(&mut self, c: &vn_core::ast::ClassDecl, bind: &BindResult) {
        let mut seen: Vec<(vn_core::Atom, bool, u8)> = Vec::new();
        let positional = c.positional_constructor();
        let positional_params = positional.iter().flat_map(|ctor| ctor.params.iter());
        for param in positional_params.chain(c.body.iter().flat_map(|member| match member {
            ClassMember::Constructor { params, .. } => params.as_slice(),
            ClassMember::Field { .. }
            | ClassMember::Method { .. }
            | ClassMember::Property { .. }
            | ClassMember::Getter { .. }
            | ClassMember::Setter { .. } => &[],
        })) {
            let declares_property = param.modifiers.is_field;
            let vn_core::ast::Pattern::Identifier { name, range, .. } = &param.pattern else {
                continue;
            };
            if !declares_property {
                continue;
            }
            if seen
                .iter()
                .any(|(other, is_static, _)| other == name && !*is_static)
            {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::DuplicateMemberName,
                        format!(
                            "the class already declares a member named '{}'",
                            bind.interner.resolve(*name)
                        ),
                    )
                    .with_range(*range),
                );
            }
            seen.push((*name, false, 0u8));
        }
        for member in &c.body {
            let (key, modifiers, range, role) = match member {
                ClassMember::Method {
                    key,
                    modifiers,
                    range,
                    ..
                }
                | ClassMember::Property {
                    key,
                    modifiers,
                    range,
                    ..
                } => (key, modifiers, range, 0u8),
                ClassMember::Getter {
                    key,
                    modifiers,
                    range,
                    ..
                } => (key, modifiers, range, 1u8),
                ClassMember::Setter {
                    key,
                    modifiers,
                    range,
                    ..
                } => (key, modifiers, range, 2u8),
                ClassMember::Constructor { .. } | ClassMember::Field { .. } => continue,
            };
            let clash = seen.iter().any(|(name, is_static, other)| {
                name == key
                    && *is_static == modifiers.is_static
                    && (*other == role || *other == 0 || role == 0)
            });
            if clash {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::DuplicateMemberName,
                        format!(
                            "the class already declares a member named '{}'",
                            bind.interner.resolve(*key)
                        ),
                    )
                    .with_range(*range),
                );
            }
            seen.push((*key, modifiers.is_static, role));
        }
    }

    pub(super) fn check_implements(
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

    fn class_contract_satisfied(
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

    fn lineage_is_generic(&self, class: &str, bind: &BindResult) -> bool {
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
