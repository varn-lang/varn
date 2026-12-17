use vn_core::ast::decorators::is_builtin;
use vn_core::ast::types::Decorator;
use vn_core::ast::{
    Arg, ArrayEl, AstArena, ClassDecl, ClassMember, Decl, ExportDecl, ExprId, ExprKind,
    ExtensionMember, ObjectProp, Pattern, Program, StmtKind, TemplatePart, UnaryOp,
};
use vn_core::{Atom, AtomInterner, RuntimeKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopLevelEffect {
    Statement,
    Initializer,
    Pattern,
    Decorator,
    ClassHeritage,
    StaticInitializer,
}

impl std::fmt::Display for TopLevelEffect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Statement => "a top-level statement that is not a declaration",
            Self::Initializer => {
                "an initializer that is not a literal, a function or a literal aggregate"
            }
            Self::Pattern => "a destructuring declaration",
            Self::Decorator => "a decorator",
            Self::ClassHeritage => "a class heritage that is not a plain name",
            Self::StaticInitializer => "a static initializer that is not a literal",
        })
    }
}

pub fn first_top_level_effect(
    program: &Program,
    arena: &AstArena,
    interner: &AtomInterner,
) -> Option<TopLevelEffect> {
    let scan = Scan {
        arena,
        interner,
        plain_structs: plain_structs(program, arena),
    };
    program
        .body
        .iter()
        .find_map(|&stmt| match &arena.stmt(stmt).kind {
            StmtKind::Decl(decl) => scan.decl(decl),
            StmtKind::Empty => None,
            StmtKind::Block { .. }
            | StmtKind::Expr { .. }
            | StmtKind::Error
            | StmtKind::If { .. }
            | StmtKind::While { .. }
            | StmtKind::DoWhile { .. }
            | StmtKind::For { .. }
            | StmtKind::ForOf { .. }
            | StmtKind::Return { .. }
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Throw { .. }
            | StmtKind::Try { .. }
            | StmtKind::Using { .. } => Some(TopLevelEffect::Statement),
        })
}

struct Scan<'a> {
    arena: &'a AstArena,
    interner: &'a AtomInterner,
    plain_structs: Vec<Atom>,
}

fn declared_class(decl: &Decl) -> Option<&ClassDecl> {
    match decl {
        Decl::Class(class) => Some(class),
        Decl::Export(ExportDecl::Decl { declaration, .. }) => declared_class(declaration),
        Decl::Export(ExportDecl::Named { .. } | ExportDecl::All { .. })
        | Decl::Variable(_)
        | Decl::Function(_)
        | Decl::Interface(_)
        | Decl::TypeAlias(_)
        | Decl::Enum(_)
        | Decl::Namespace(_)
        | Decl::Import(_)
        | Decl::Extension(_) => None,
    }
}

fn plain_structs(program: &Program, arena: &AstArena) -> Vec<Atom> {
    program
        .body
        .iter()
        .filter_map(|&stmt| {
            let StmtKind::Decl(decl) = &arena.stmt(stmt).kind else {
                return None;
            };
            let class = declared_class(decl)?;
            let runs_no_code = class.is_struct
                && !class
                    .body
                    .iter()
                    .any(|m| matches!(m, ClassMember::Constructor { .. }));
            runs_no_code.then_some(class.id).flatten()
        })
        .collect()
}

impl Scan<'_> {
    fn decl(&self, decl: &Decl) -> Option<TopLevelEffect> {
        match decl {
            Decl::Variable(variable) => variable.declarators.iter().find_map(|d| {
                if !matches!(d.id, Pattern::Identifier { .. }) {
                    return Some(TopLevelEffect::Pattern);
                }
                d.init
                    .filter(|&init| !self.pure(init))
                    .map(|_| TopLevelEffect::Initializer)
            }),
            Decl::Function(function) => self
                .runs_decorator(&function.decorators)
                .then_some(TopLevelEffect::Decorator),
            Decl::Class(class) => self.class(class),
            Decl::Interface(_) | Decl::TypeAlias(_) | Decl::Import(_) => None,
            Decl::Enum(en) => en
                .members
                .iter()
                .find_map(|m| {
                    m.init
                        .into_iter()
                        .chain(m.args.iter().copied())
                        .find(|&e| !self.pure(e))
                        .map(|_| TopLevelEffect::Initializer)
                })
                .or_else(|| en.body.iter().find_map(|m| self.member(m))),
            Decl::Namespace(ns) => ns.body.iter().find_map(|d| self.decl(d)),
            Decl::Export(export) => match export {
                ExportDecl::Named { .. } | ExportDecl::All { .. } => None,
                ExportDecl::Decl { declaration, .. } => self.decl(declaration),
            },
            Decl::Extension(extension) => extension.members.iter().find_map(|m| match m {
                ExtensionMember::Method(function) => self
                    .runs_decorator(&function.decorators)
                    .then_some(TopLevelEffect::Decorator),
                ExtensionMember::Getter { .. } | ExtensionMember::Setter { .. } => None,
            }),
        }
    }

    fn runs_decorator(&self, decorators: &[Decorator]) -> bool {
        decorators
            .iter()
            .any(|d| !is_builtin(self.arena, self.interner, d))
    }

    fn class(&self, class: &ClassDecl) -> Option<TopLevelEffect> {
        if self.runs_decorator(&class.decorators) {
            return Some(TopLevelEffect::Decorator);
        }
        if let Some(parent) = class.super_class
            && !matches!(self.arena.expr(parent).kind, ExprKind::Identifier { .. })
        {
            return Some(TopLevelEffect::ClassHeritage);
        }
        class.body.iter().find_map(|m| self.member(m))
    }

    fn member(&self, member: &ClassMember) -> Option<TopLevelEffect> {
        match member {
            ClassMember::Constructor { decorators, .. }
            | ClassMember::Method { decorators, .. }
            | ClassMember::Getter { decorators, .. }
            | ClassMember::Setter { decorators, .. }
                if self.runs_decorator(decorators) =>
            {
                Some(TopLevelEffect::Decorator)
            }
            ClassMember::Property {
                init,
                modifiers,
                decorators,
                ..
            } => {
                if self.runs_decorator(decorators) {
                    Some(TopLevelEffect::Decorator)
                } else if modifiers.is_static && init.is_some_and(|e| !self.pure(e)) {
                    Some(TopLevelEffect::StaticInitializer)
                } else {
                    None
                }
            }
            ClassMember::Constructor { .. }
            | ClassMember::Method { .. }
            | ClassMember::Getter { .. }
            | ClassMember::Setter { .. }
            | ClassMember::Field { .. } => None,
        }
    }

    fn pure(&self, expr: ExprId) -> bool {
        match &self.arena.expr(expr).kind {
            ExprKind::IntLiteral { .. }
            | ExprKind::FloatLiteral { .. }
            | ExprKind::BigIntLiteral { .. }
            | ExprKind::DecimalLiteral { .. }
            | ExprKind::StrLiteral { .. }
            | ExprKind::CharLiteral { .. }
            | ExprKind::BoolLiteral { .. }
            | ExprKind::NullLiteral
            | ExprKind::Identifier { .. }
            | ExprKind::Function { .. }
            | ExprKind::Arrow { .. } => true,
            ExprKind::Template { parts } => {
                parts.iter().all(|p| matches!(p, TemplatePart::Literal(_)))
            }
            ExprKind::Array { elements } => elements.iter().all(|e| match e {
                ArrayEl::Expr(e) => self.pure(*e),
                ArrayEl::Hole => true,
                ArrayEl::Spread(_) => false,
            }),
            ExprKind::Object { properties } => properties.iter().all(|p| match p {
                ObjectProp::Property { value, .. } => self.pure(*value),
                ObjectProp::Spread { .. } => false,
            }),
            ExprKind::Unary {
                op: UnaryOp::Minus | UnaryOp::Plus,
                operand,
                ..
            } => matches!(
                self.arena.expr(*operand).kind,
                ExprKind::IntLiteral { .. } | ExprKind::FloatLiteral { .. }
            ),
            ExprKind::Paren { expression } => self.pure(*expression),
            ExprKind::New { callee, args, .. } => {
                let ExprKind::Identifier { name } = self.arena.expr(*callee).kind else {
                    return false;
                };
                let builtin = self.interner.resolve(name);
                let constructs_pure_value = builtin == RuntimeKind::Map.name()
                    || builtin == RuntimeKind::Set.name()
                    || self.plain_structs.contains(&name);
                constructs_pure_value
                    && args.iter().all(|a| match a {
                        Arg::Positional(e) | Arg::Named { value: e, .. } => self.pure(*e),
                        Arg::Spread(_) => false,
                    })
            }
            ExprKind::TaggedTemplate { .. }
            | ExprKind::Missing
            | ExprKind::This
            | ExprKind::Super
            | ExprKind::ImportMeta(_)
            | ExprKind::Unary { .. }
            | ExprKind::Update { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Member { .. }
            | ExprKind::Call { .. }
            | ExprKind::Sequence { .. }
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
            | ExprKind::MetaAccess { .. } => false,
        }
    }
}
