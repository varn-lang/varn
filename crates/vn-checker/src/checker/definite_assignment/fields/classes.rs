use super::*;

impl<'r> Checker<'r> {
    pub(in super::super) fn check_class_fields(&mut self, class: &ClassDecl, bind: &BindResult) {
        if class.modifiers.is_declare
            || class.modifiers.is_native
            || (class.is_struct && class.positional_constructor().is_some())
        {
            return;
        }
        let fields = fields_of(class, false);
        self.check_initializer_order(&fields, Receiver::This, bind);
        if let Some(id) = class.id {
            self.check_initializer_order(&fields_of(class, true), Receiver::Class(id), bind);
        }

        let required: FxHashSet<Atom> = fields
            .iter()
            .filter(|f| f.required)
            .map(|f| f.name)
            .collect();
        if required.is_empty() {
            return;
        }
        let constructors: Vec<_> = class
            .body
            .iter()
            .filter_map(|m| match m {
                ClassMember::Constructor { body, .. } => Some(*body),
                ClassMember::Field { .. }
                | ClassMember::Method { .. }
                | ClassMember::Property { .. }
                | ClassMember::Getter { .. }
                | ClassMember::Setter { .. } => None,
            })
            .collect();

        let mut unassigned: FxHashSet<Atom> = FxHashSet::default();
        if constructors.is_empty() {
            unassigned.clone_from(&required);
        }
        for body in constructors {
            let mut flow = CtorFlow::new(self.ast_arena, &required);
            flow.run(body);
            unassigned.extend(flow.unassigned_at_exit.iter().copied());
            for (name, range, assigned) in &flow.member_states {
                let mut visited = FxHashSet::default();
                let reads = self.private_method_reads(class, *name, &required, &mut visited);
                for field in reads.into_iter().filter(|f| !assigned.contains(f)) {
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::UseBeforeAssignment,
                            format!(
                                "'{}' reads field '{}' before the constructor assigns it",
                                bind.interner.resolve(*name),
                                bind.interner.resolve(field)
                            ),
                        )
                        .with_range(*range),
                    );
                }
            }
            for range in flow.early_escapes {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::UseBeforeAssignment,
                        "`this` is used before the constructor has assigned every field: assign them first",
                    )
                    .with_range(range),
                );
            }
            for (field, range) in flow.early_reads {
                let name = bind.interner.resolve(field);
                self.emit(
                    Diagnostic::error(
                        ErrorCode::UseBeforeAssignment,
                        format!("field '{name}' is read before the constructor assigns it"),
                    )
                    .with_range(range),
                );
            }
        }
        for field in fields.iter().filter(|f| unassigned.contains(&f.name)) {
            let name = bind.interner.resolve(field.name);
            self.emit(
                Diagnostic::error(
                    ErrorCode::UninitializedField,
                    format!(
                        "field '{name}' is not initialized: give it an initializer, make it nullable or assign it on every path of the constructor"
                    ),
                )
                .with_range(field.range),
            );
        }
    }
}
