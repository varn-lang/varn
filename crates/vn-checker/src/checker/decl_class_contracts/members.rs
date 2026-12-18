use super::*;

impl<'r> Checker<'r> {
    pub(in super::super) fn check_abstract_members(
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

    pub(in super::super) fn check_struct_constructor(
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

    pub(in super::super) fn check_member_names(
        &mut self,
        c: &vn_core::ast::ClassDecl,
        bind: &BindResult,
    ) {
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
}
