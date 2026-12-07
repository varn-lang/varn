use super::ctor_flow::CtorFlow;
use crate::checker::Checker;
use rustc_hash::FxHashSet;
use vn_core::ast::{ClassDecl, ClassMember, ExprId, StmtId, Visibility};
use vn_core::{Atom, Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::{ClassMemberInfo, ClassMemberKind};

enum Entry {
    Body(StmtId),
    Initializer(ExprId),
}

enum Dispatch {
    Direct,
    Private(Vec<StmtId>),
    Overridable,
}

fn own_dispatch(class: &ClassDecl, name: Atom) -> Option<Dispatch> {
    let mut private_bodies = Vec::new();
    let mut found = false;
    for member in &class.body {
        match member {
            ClassMember::Property { key, modifiers, .. }
                if *key == name && !modifiers.is_static =>
            {
                return Some(Dispatch::Direct)
            }
            ClassMember::Field { key, .. } if *key == name => return Some(Dispatch::Direct),
            ClassMember::Method {
                key,
                modifiers,
                body,
                ..
            }
            | ClassMember::Getter {
                key,
                modifiers,
                body,
                ..
            }
            | ClassMember::Setter {
                key,
                modifiers,
                body,
                ..
            } if *key == name && !modifiers.is_static => {
                if modifiers.visibility != Some(Visibility::Private) {
                    return Some(Dispatch::Overridable);
                }
                found = true;
                private_bodies.extend(*body);
            }
            ClassMember::Property { .. }
            | ClassMember::Field { .. }
            | ClassMember::Method { .. }
            | ClassMember::Getter { .. }
            | ClassMember::Setter { .. }
            | ClassMember::Constructor { .. }
            | ClassMember::StaticBlock { .. } => {}
        }
    }
    found.then_some(Dispatch::Private(private_bodies))
}

fn inherited_dispatch(inherited: &[ClassMemberInfo], name: &str) -> Dispatch {
    let overridable = inherited.iter().any(|member| {
        member.name.as_ref() == name
            && !member.is_static
            && member.visibility != Some(Visibility::Private)
            && match member.kind {
                ClassMemberKind::Method | ClassMemberKind::Function => true,
                ClassMemberKind::Getter | ClassMemberKind::Setter => true,
                ClassMemberKind::Property
                | ClassMemberKind::Variable
                | ClassMemberKind::Constructor
                | ClassMemberKind::Type(_) => false,
            }
    });
    if overridable {
        Dispatch::Overridable
    } else {
        Dispatch::Direct
    }
}

impl<'r> Checker<'r> {
    pub(crate) fn first_receiver_use(
        &self,
        stmts: &[StmtId],
    ) -> Option<vn_core::source::SourceRange> {
        let required = FxHashSet::default();
        let mut flow = CtorFlow::new(self.ast_arena, &required);
        flow.run_stmts(stmts);
        flow.this_members
            .iter()
            .map(|(_, range)| *range)
            .chain(flow.bare_receivers.iter().copied())
            .min_by_key(|range| range.start.offset)
    }

    pub(in crate::checker) fn check_construction_dispatch(
        &mut self,
        class: &ClassDecl,
        inherited: &[ClassMemberInfo],
        bind: &BindResult,
    ) {
        if class.is_struct || class.modifiers.is_declare || class.modifiers.is_native {
            return;
        }
        let mut pending: Vec<Entry> = Vec::new();
        for member in &class.body {
            match member {
                ClassMember::Constructor { body, .. } => pending.push(Entry::Body(*body)),
                ClassMember::Property {
                    init: Some(init),
                    modifiers,
                    ..
                } if !modifiers.is_static => pending.push(Entry::Initializer(*init)),
                ClassMember::Property { .. }
                | ClassMember::Field { .. }
                | ClassMember::Method { .. }
                | ClassMember::Getter { .. }
                | ClassMember::Setter { .. }
                | ClassMember::StaticBlock { .. } => {}
            }
        }
        let required = FxHashSet::default();
        let mut expanded: FxHashSet<Atom> = FxHashSet::default();
        let mut reported: FxHashSet<(u32, u32)> = FxHashSet::default();
        while let Some(entry) = pending.pop() {
            let mut flow = CtorFlow::new(self.ast_arena, &required);
            match entry {
                Entry::Body(body) => flow.run(body),
                Entry::Initializer(init) => flow.run_expr(init),
            }
            for (name, range) in flow.this_members {
                let dispatch = own_dispatch(class, name)
                    .unwrap_or_else(|| inherited_dispatch(inherited, bind.interner.resolve(name)));
                match dispatch {
                    Dispatch::Direct => {}
                    Dispatch::Private(bodies) => {
                        if expanded.insert(name) {
                            pending.extend(bodies.into_iter().map(Entry::Body));
                        }
                    }
                    Dispatch::Overridable => {
                        if !reported.insert((range.start.offset, range.end.offset)) {
                            continue;
                        }
                        let text = bind.interner.resolve(name);
                        self.emit(
                            Diagnostic::error(
                                ErrorCode::DispatchDuringConstruction,
                                format!(
                                    "'{text}' is reached through `this` while the object is still being built, and a subclass can override it and read fields that do not exist yet: make '{text}' private, or call it once construction is over"
                                ),
                            )
                            .with_range(range),
                        );
                    }
                }
            }
        }
    }
}
