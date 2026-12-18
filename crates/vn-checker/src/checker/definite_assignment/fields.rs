use super::ctor_flow::CtorFlow;
use super::patterns::walk_expr_children;
use crate::checker::Checker;
use rustc_hash::FxHashSet;
use vn_core::ast::{AstTypeKind, ClassDecl, ClassMember, ExprId, ExprKind, TypeNode};
use vn_core::source::SourceRange;
use vn_core::{Atom, Diagnostic, ErrorCode, LangPrimitive, TypeKind};
use vn_sem::bind::BindResult;

fn admits_null(kind: &AstTypeKind) -> bool {
    match kind {
        TypeKind::Primitive(LangPrimitive::Null | LangPrimitive::Unknown) => true,
        TypeKind::Union(members) => members.iter().any(|m| admits_null(&m.kind)),
        TypeKind::Primitive(_)
        | TypeKind::Unique(..)
        | TypeKind::Literal(_)
        | TypeKind::This
        | TypeKind::Array(_)
        | TypeKind::Tuple(_)
        | TypeKind::Named(..)
        | TypeKind::Generic(..)
        | TypeKind::Fn(_)
        | TypeKind::Record(_)
        | TypeKind::Interface(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => false,
    }
}

struct Field {
    name: Atom,
    range: SourceRange,
    init: Option<ExprId>,
    required: bool,
}

#[derive(Clone, Copy)]
enum Receiver {
    This,
    Class(Atom),
}

impl Receiver {
    fn is_object(self, arena: &vn_core::ast::AstArena, object: ExprId) -> bool {
        match (self, &arena.expr(object).kind) {
            (Receiver::This, ExprKind::This) => true,
            (Receiver::Class(class), ExprKind::Identifier { name }) => *name == class,
            (Receiver::This, _) | (Receiver::Class(_), _) => false,
        }
    }
}

fn fields_of(class: &ClassDecl, is_static: bool) -> Vec<Field> {
    class
        .body
        .iter()
        .filter_map(|member| {
            let (key, type_ann, init, modifiers, range) = match member {
                ClassMember::Property {
                    key,
                    type_ann,
                    init,
                    modifiers,
                    range,
                    ..
                } => (key, type_ann.as_ref(), init, modifiers.clone(), range),
                ClassMember::Field {
                    key,
                    type_ann,
                    default,
                    range,
                    ..
                } => (
                    key,
                    Some(type_ann),
                    default,
                    vn_core::ast::operators::Modifiers::default(),
                    range,
                ),
                ClassMember::Constructor { .. }
                | ClassMember::Method { .. }
                | ClassMember::Getter { .. }
                | ClassMember::Setter { .. } => return None,
            };
            if modifiers.is_static != is_static || modifiers.is_abstract || modifiers.is_declare {
                return None;
            }
            let ann: Option<&TypeNode> = type_ann;
            let required = init.is_none() && ann.is_some_and(|a| !admits_null(&a.kind));
            Some(Field {
                name: *key,
                range: *range,
                init: *init,
                required,
            })
        })
        .collect()
}

impl<'r> Checker<'r> {
    pub(super) fn check_single_assignment(&mut self, class: &ClassDecl, bind: &BindResult) {
        if class.modifiers.is_declare || class.modifiers.is_native {
            return;
        }
        let mut once: FxHashSet<Atom> = FxHashSet::default();
        let mut initialized: FxHashSet<Atom> = FxHashSet::default();
        let mut declared: rustc_hash::FxHashMap<Atom, SourceRange> =
            rustc_hash::FxHashMap::default();
        for member in &class.body {
            let (key, init, modifiers, key_range) = match member {
                ClassMember::Property {
                    key,
                    init,
                    modifiers,
                    key_range,
                    ..
                } => (key, init, modifiers.clone(), key_range),
                ClassMember::Field {
                    key,
                    default,
                    key_range,
                    ..
                } => (
                    key,
                    default,
                    vn_core::ast::operators::Modifiers::default(),
                    key_range,
                ),
                ClassMember::Constructor { .. }
                | ClassMember::Method { .. }
                | ClassMember::Getter { .. }
                | ClassMember::Setter { .. } => continue,
            };
            if modifiers.is_static
                || modifiers.is_abstract
                || modifiers.is_declare
                || modifiers.is_mut
            {
                continue;
            }
            once.insert(*key);
            declared.insert(*key, *key_range);
            if init.is_some() {
                initialized.insert(*key);
            }
        }
        if once.is_empty() {
            return;
        }
        let none: FxHashSet<Atom> = FxHashSet::default();
        for member in &class.body {
            let ClassMember::Constructor { body, .. } = member else {
                continue;
            };
            let mut flow = CtorFlow::new(self.ast_arena, &none);
            flow.run_seeded(*body, initialized.clone());
            for (field, range) in flow.reassigned {
                if !once.contains(&field) {
                    continue;
                }
                let mut diagnostic = Diagnostic::error(
                        ErrorCode::NotAssignable,
                        format!(
                            "cannot assign to field '{}' again: an immutable field is set once, by its initializer or by the constructor; declare it `mut` to write it more than once",
                            bind.interner.resolve(field)
                        ),
                    )
                    .with_range(range);
                if let Some(site) = declared.get(&field) {
                    diagnostic = diagnostic.with_related(
                        "the field is declared here",
                        self.source_file.clone(),
                        *site,
                    );
                }
                self.emit(diagnostic);
            }
        }
    }

    pub(super) fn check_class_fields(&mut self, class: &ClassDecl, bind: &BindResult) {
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

    fn private_method_reads(
        &self,
        class: &ClassDecl,
        name: Atom,
        required: &FxHashSet<Atom>,
        visited: &mut FxHashSet<Atom>,
    ) -> Vec<Atom> {
        if !visited.insert(name) {
            return Vec::new();
        }
        let mut reads: Vec<Atom> = Vec::new();
        for member in &class.body {
            let ClassMember::Method {
                key,
                modifiers,
                body: Some(body),
                ..
            } = member
            else {
                continue;
            };
            if *key != name
                || modifiers.is_static
                || modifiers.visibility != Some(vn_core::ast::Visibility::Private)
            {
                continue;
            }
            let mut flow = CtorFlow::new(self.ast_arena, required);
            flow.run(*body);
            reads.extend(flow.early_reads.iter().map(|(field, _)| *field));
            for (callee, _, _) in &flow.member_states {
                reads.extend(self.private_method_reads(class, *callee, required, visited));
            }
        }
        let mut unique: Vec<Atom> = Vec::new();
        for field in reads {
            if !unique.contains(&field) {
                unique.push(field);
            }
        }
        unique
    }

    fn check_initializer_order(&mut self, fields: &[Field], receiver: Receiver, bind: &BindResult) {
        for (at, field) in fields.iter().enumerate() {
            let Some(init) = field.init else {
                continue;
            };
            let ready: FxHashSet<Atom> = fields[..at]
                .iter()
                .filter(|f| f.init.is_some() || !f.required)
                .map(|f| f.name)
                .collect();
            let declared: FxHashSet<Atom> = fields.iter().map(|f| f.name).collect();
            let mut reads = Vec::new();
            self.collect_member_reads(init, receiver, &mut reads);
            for (name, range) in reads {
                let nullable_later = fields
                    .iter()
                    .any(|f| f.name == name && !f.required && f.init.is_none());
                if declared.contains(&name) && !ready.contains(&name) && !nullable_later {
                    let text = bind.interner.resolve(name);
                    self.emit(
                        Diagnostic::error(
                            ErrorCode::UseBeforeAssignment,
                            format!(
                                "field '{text}' is read in an initializer before it is initialized"
                            ),
                        )
                        .with_range(range),
                    );
                }
            }
        }
    }

    fn collect_member_reads(
        &self,
        e: ExprId,
        receiver: Receiver,
        out: &mut Vec<(Atom, SourceRange)>,
    ) {
        let arena = self.ast_arena;
        match &arena.expr(e).kind {
            ExprKind::Function { .. } | ExprKind::Arrow { .. } => {}
            ExprKind::Member {
                object,
                property,
                computed: false,
                ..
            } if receiver.is_object(arena, *object) => {
                if let ExprKind::Identifier { name } = &arena.expr(*property).kind {
                    out.push((*name, arena.expr(e).range));
                }
            }
            ExprKind::IntLiteral { .. }
            | ExprKind::FloatLiteral { .. }
            | ExprKind::BigIntLiteral { .. }
            | ExprKind::DecimalLiteral { .. }
            | ExprKind::StrLiteral { .. }
            | ExprKind::CharLiteral { .. }
            | ExprKind::BoolLiteral { .. }
            | ExprKind::NullLiteral
            | ExprKind::Template { .. }
            | ExprKind::TaggedTemplate { .. }
            | ExprKind::Identifier { .. }
            | ExprKind::Missing
            | ExprKind::This
            | ExprKind::Super
            | ExprKind::ImportMeta(_)
            | ExprKind::Array { .. }
            | ExprKind::Object { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Update { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Member { .. }
            | ExprKind::Call { .. }
            | ExprKind::New { .. }
            | ExprKind::Sequence { .. }
            | ExprKind::Paren { .. }
            | ExprKind::Await { .. }
            | ExprKind::Yield { .. }
            | ExprKind::Spread { .. }
            | ExprKind::Pipeline { .. }
            | ExprKind::Range { .. }
            | ExprKind::NonNull { .. }
            | ExprKind::Try { .. }
            | ExprKind::As { .. }
            | ExprKind::Match { .. }
            | ExprKind::Is { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => walk_expr_children(e, arena, &mut |c| {
                self.collect_member_reads(c, receiver, out)
            }),
        }
    }
}
