use std::collections::BTreeMap;
use vn_core::ast::decorators::capability_labels;
use vn_core::ast::{
    AstArena, ClassMember, Decl, Decorator, ExportDecl, ExprKind, ImportSpecifier, Pattern,
    Program, StmtKind,
};
use vn_core::sandbox::Capability;
use vn_core::source::SourceRange;
use vn_core::AtomInterner;

#[derive(Clone, Debug)]
pub(super) struct Binding {
    pub source: String,
    pub member: Option<String>,
}

#[derive(Debug)]
pub(super) enum Target {
    Local(String),
    Imported(Binding),
}

#[derive(Debug)]
pub(super) struct Use {
    pub target: Target,
    pub range: SourceRange,
}

#[derive(Default)]
pub(super) struct Declared {
    pub mask: u64,
    pub uses: Vec<Use>,
}

#[derive(Default)]
pub(super) struct Facts {
    pub declarations: BTreeMap<String, Declared>,
    pub load: Declared,
    pub dependencies: Vec<(String, SourceRange)>,
    pub exported: BTreeMap<String, Use>,
    pub forwarded: Vec<(String, SourceRange)>,
}

struct Reader<'a> {
    arena: &'a AstArena,
    interner: &'a AtomInterner,
    imports: BTreeMap<String, Binding>,
    spans: Vec<(u32, u32, Vec<String>)>,
    facts: Facts,
}

pub(super) fn read(program: &Program, arena: &AstArena, interner: &AtomInterner) -> Facts {
    let mut reader = Reader {
        arena,
        interner,
        imports: BTreeMap::new(),
        spans: Vec::new(),
        facts: Facts::default(),
    };
    for stmt in &program.body {
        if let StmtKind::Decl(decl) = &arena.stmt(*stmt).kind {
            reader.declaration(decl, false);
        }
    }
    reader.uses();
    reader.facts
}

impl Reader<'_> {
    fn text(&self, atom: vn_core::Atom) -> String {
        self.interner.resolve(atom).to_string()
    }

    fn declaration(&mut self, decl: &Decl, exported: bool) {
        let (names, mask) = match decl {
            Decl::Variable(d) => {
                let mut names = Vec::new();
                for declarator in &d.declarators {
                    self.pattern_names(&declarator.id, &mut names);
                }
                (names, 0)
            }
            Decl::Function(d) => (vec![self.text(d.id)], self.mask(&d.decorators)),
            Decl::Class(d) => {
                let members = d.body.iter().fold(0, |mask, member| {
                    mask | self.mask(member_decorators(member))
                });
                (
                    d.id.map(|id| self.text(id)).into_iter().collect(),
                    self.mask(&d.decorators) | members,
                )
            }
            Decl::Enum(d) => (vec![self.text(d.id)], 0),
            Decl::Namespace(d) => (vec![self.text(d.id)], self.namespace_mask(decl)),
            Decl::Import(d) => {
                let source = self.text(d.source);
                if !d.is_type {
                    self.facts.dependencies.push((source.clone(), d.range));
                }
                for specifier in &d.specifiers {
                    let (local, member) = match specifier {
                        ImportSpecifier::Named {
                            local, imported, ..
                        } => (*local, Some(self.text(*imported))),
                        ImportSpecifier::Namespace { local, .. } => (*local, None),
                    };
                    let local = self.text(local);
                    self.imports.insert(
                        local,
                        Binding {
                            source: source.clone(),
                            member,
                        },
                    );
                }
                return;
            }
            Decl::Export(export) => {
                self.export(export);
                return;
            }
            Decl::Extension(_) | Decl::Interface(_) | Decl::TypeAlias(_) => return,
        };
        let range = decl.range();
        for name in &names {
            self.facts
                .declarations
                .entry(name.clone())
                .or_default()
                .mask |= mask;
            if exported {
                self.facts.exported.insert(
                    name.clone(),
                    Use {
                        target: Target::Local(name.clone()),
                        range: *range,
                    },
                );
            }
        }
        self.spans
            .push((range.start.offset, range.end.offset, names));
    }

    fn export(&mut self, export: &ExportDecl) {
        match export {
            ExportDecl::Decl { declaration, .. } => self.declaration(declaration, true),
            ExportDecl::Named {
                specifiers,
                source,
                range,
                ..
            } => {
                let source = source.map(|atom| self.text(atom));
                if let Some(source) = &source {
                    self.facts.dependencies.push((source.clone(), *range));
                }
                for specifier in specifiers {
                    let local = self.text(specifier.local);
                    let target = match &source {
                        Some(source) => Target::Imported(Binding {
                            source: source.clone(),
                            member: Some(local),
                        }),
                        None => match self.imports.get(&local) {
                            Some(binding) => Target::Imported(binding.clone()),
                            None => Target::Local(local),
                        },
                    };
                    self.facts.exported.insert(
                        self.text(specifier.exported),
                        Use {
                            target,
                            range: specifier.range,
                        },
                    );
                }
            }
            ExportDecl::All {
                source,
                alias,
                range,
                ..
            } => {
                let source = self.text(*source);
                self.facts.dependencies.push((source.clone(), *range));
                match alias {
                    Some(alias) => {
                        self.facts.exported.insert(
                            self.text(*alias),
                            Use {
                                target: Target::Imported(Binding {
                                    source,
                                    member: None,
                                }),
                                range: *range,
                            },
                        );
                    }
                    None => self.facts.forwarded.push((source, *range)),
                }
            }
        }
    }

    fn pattern_names(&self, pattern: &Pattern, out: &mut Vec<String>) {
        match pattern {
            Pattern::Identifier { name, .. } => out.push(self.text(*name)),
            Pattern::Array { elements, rest, .. } => {
                for element in elements.iter().flatten() {
                    self.pattern_names(&element.pattern, out);
                }
                if let Some(rest) = rest {
                    self.pattern_names(rest, out);
                }
            }
            Pattern::Object {
                properties, rest, ..
            } => {
                for property in properties {
                    self.pattern_names(&property.value, out);
                }
                if let Some(rest) = rest {
                    self.pattern_names(rest, out);
                }
            }
            Pattern::Rest { argument, .. } => self.pattern_names(argument, out),
            Pattern::Assignment { left, .. } => self.pattern_names(left, out),
        }
    }

    fn mask(&self, decorators: &[Decorator]) -> u64 {
        capability_labels(self.arena, self.interner, decorators)
            .ok()
            .flatten()
            .unwrap_or_default()
            .iter()
            .filter_map(|domain| Capability::of(domain))
            .fold(0, |mask, capability| mask | capability.bit())
    }

    fn namespace_mask(&self, decl: &Decl) -> u64 {
        match decl {
            Decl::Namespace(namespace) => namespace
                .body
                .iter()
                .fold(0, |mask, inner| mask | self.namespace_mask(inner)),
            Decl::Function(d) => self.mask(&d.decorators),
            Decl::Class(d) => d
                .body
                .iter()
                .fold(self.mask(&d.decorators), |mask, member| {
                    mask | self.mask(member_decorators(member))
                }),
            Decl::Export(ExportDecl::Decl { declaration, .. }) => self.namespace_mask(declaration),
            Decl::Export(ExportDecl::Named { .. } | ExportDecl::All { .. })
            | Decl::Variable(_)
            | Decl::Interface(_)
            | Decl::TypeAlias(_)
            | Decl::Enum(_)
            | Decl::Import(_)
            | Decl::Extension(_) => 0,
        }
    }

    fn uses(&mut self) {
        let mut through_namespace = std::collections::BTreeSet::new();
        let mut found: Vec<Use> = Vec::new();
        for node in self.arena.exprs() {
            let ExprKind::Member {
                object,
                property,
                computed: false,
                ..
            } = &node.kind
            else {
                continue;
            };
            let object = self.arena.expr(*object);
            let (ExprKind::Identifier { name }, ExprKind::Identifier { name: member }) =
                (&object.kind, &self.arena.expr(*property).kind)
            else {
                continue;
            };
            if let Some(binding) = self.imports.get(self.interner.resolve(*name))
                && binding.member.is_none()
            {
                through_namespace.insert(object.range.start.offset);
                found.push(Use {
                    target: Target::Imported(Binding {
                        source: binding.source.clone(),
                        member: Some(self.text(*member)),
                    }),
                    range: node.range,
                });
            }
        }
        for node in self.arena.exprs() {
            let ExprKind::Identifier { name } = &node.kind else {
                continue;
            };
            if through_namespace.contains(&node.range.start.offset) {
                continue;
            }
            let name = self.interner.resolve(*name);
            let target = match self.imports.get(name) {
                Some(binding) => Target::Imported(binding.clone()),
                None if self.facts.declarations.contains_key(name) => {
                    Target::Local(name.to_string())
                }
                None => continue,
            };
            found.push(Use {
                target,
                range: node.range,
            });
        }
        for used in found {
            let at = used.range.start.offset;
            let owners = self
                .spans
                .iter()
                .find(|(start, end, _)| *start <= at && at < *end)
                .map(|(_, _, names)| names.clone())
                .unwrap_or_default();
            match owners.as_slice() {
                [] => self.facts.load.uses.push(used),
                names => {
                    for name in names {
                        let target = match &used.target {
                            Target::Local(local) => Target::Local(local.clone()),
                            Target::Imported(binding) => Target::Imported(binding.clone()),
                        };
                        self.facts
                            .declarations
                            .entry(name.clone())
                            .or_default()
                            .uses
                            .push(Use {
                                target,
                                range: used.range,
                            });
                    }
                }
            }
        }
    }
}

fn member_decorators(member: &ClassMember) -> &[Decorator] {
    match member {
        ClassMember::Constructor { decorators, .. }
        | ClassMember::Method { decorators, .. }
        | ClassMember::Property { decorators, .. }
        | ClassMember::Getter { decorators, .. }
        | ClassMember::Setter { decorators, .. } => decorators,
        ClassMember::Field { .. } => &[],
    }
}
