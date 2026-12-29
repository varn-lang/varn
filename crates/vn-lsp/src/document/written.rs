use vn_core::ast::{
    AstId, ClassMember, Decl, EnumDecl, ExportDecl, ExprKind, ExtensionMember, ForInit,
    InterfaceMember, ObjectProp, Param, PropKey, StmtKind, TypeNode, TypeParam, VarDeclarator,
};
use vn_core::{Atom, SourceRange, TypeKind};

use super::DocumentState;

pub enum Form<'a> {
    Annotation(&'a TypeNode),
    Literal(AstId),
}

pub struct Shape<'a> {
    pub fields: Vec<(String, u32)>,
    pub form: Form<'a>,
}

pub struct Written<'a> {
    state: &'a DocumentState,
    pub shapes: Vec<Shape<'a>>,
    pub names: Vec<u32>,
    pub keys: Vec<u32>,
}

impl DocumentState {
    pub fn written(&self) -> Written<'_> {
        let mut found = Written {
            state: self,
            shapes: Vec::new(),
            names: Vec::new(),
            keys: Vec::new(),
        };
        for stmt in self.ast_arena.stmts() {
            found.stmt(&stmt.kind);
        }
        for (at, expr) in self.ast_arena.exprs().enumerate() {
            found.expr(at as AstId, &expr.kind);
        }
        found
    }
}

impl<'a> Written<'a> {
    pub fn state(&self) -> &'a DocumentState {
        self.state
    }

    fn stmt(&mut self, kind: &'a StmtKind) {
        match kind {
            StmtKind::Decl(decl) => self.decl(decl),
            StmtKind::For { init, .. } => match init.as_deref() {
                Some(ForInit::Var { declarators, .. }) => self.declarators(declarators),
                Some(ForInit::Expr(_)) | None => {}
            },
            StmtKind::Try { catches, .. } => {
                for clause in catches {
                    self.ty(clause.type_ann.as_ref());
                }
            }
            StmtKind::Using { declarations, .. } => self.declarators(declarations),
            StmtKind::Block { .. }
            | StmtKind::Empty
            | StmtKind::Expr { .. }
            | StmtKind::Error
            | StmtKind::If { .. }
            | StmtKind::While { .. }
            | StmtKind::DoWhile { .. }
            | StmtKind::ForOf { .. }
            | StmtKind::Return { .. }
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Throw { .. } => {}
        }
    }

    fn decl(&mut self, decl: &'a Decl) {
        match decl {
            Decl::Variable(v) => self.declarators(&v.declarators),
            Decl::Function(f) => {
                self.signature(&f.type_params, &f.params, f.return_type.as_ref());
            }
            Decl::Class(c) => {
                self.type_params(&c.type_params);
                self.types(&c.super_type_args);
                self.types(&c.implements);
                self.class_members(&c.body);
            }
            Decl::Interface(i) => {
                self.type_params(&i.type_params);
                self.types(&i.extends);
                self.interface_members(&i.body);
            }
            Decl::TypeAlias(t) => {
                self.type_params(&t.type_params);
                self.ty(Some(&t.alias));
            }
            Decl::Enum(e) => self.enumeration(e),
            Decl::Namespace(n) => {
                for inner in &n.body {
                    self.decl(inner);
                }
            }
            Decl::Extension(e) => {
                self.type_params(&e.type_params);
                self.ty(Some(&e.target));
                for member in &e.members {
                    self.extension_member(member);
                }
            }
            Decl::Export(ExportDecl::Decl { declaration, .. }) => self.decl(declaration),
            Decl::Export(ExportDecl::Named { .. } | ExportDecl::All { .. }) | Decl::Import(_) => {}
        }
    }

    fn enumeration(&mut self, e: &'a EnumDecl) {
        self.type_params(&e.type_params);
        self.types(&e.implements);
        for variant in &e.members {
            for field in &variant.payload_fields {
                if self.state.source_text(field.name_range) == self.state.name(field.name) {
                    self.name(&field.name_range);
                }
                self.ty(Some(&field.ty));
            }
        }
        self.class_members(&e.body);
    }

    fn extension_member(&mut self, member: &'a ExtensionMember) {
        match member {
            ExtensionMember::Method(f) => {
                self.names.push(f.id_at.offset);
                self.signature(&f.type_params, &f.params, f.return_type.as_ref());
            }
            ExtensionMember::Getter {
                key_range,
                return_type,
                ..
            } => {
                self.name(key_range);
                self.ty(return_type.as_ref());
            }
            ExtensionMember::Setter {
                key_range, param, ..
            } => {
                self.name(key_range);
                self.params(std::slice::from_ref(param));
            }
        }
    }

    fn class_members(&mut self, members: &'a [ClassMember]) {
        for member in members {
            match member {
                ClassMember::Constructor { params, range, .. } => {
                    self.name(range);
                    self.params(params);
                }
                ClassMember::Method {
                    key_range,
                    type_params,
                    params,
                    return_type,
                    ..
                } => {
                    self.name(key_range);
                    self.signature(type_params, params, return_type.as_ref());
                }
                ClassMember::Property {
                    key_range,
                    type_ann,
                    ..
                } => {
                    self.name(key_range);
                    self.ty(type_ann.as_ref());
                }
                ClassMember::Getter {
                    key_range,
                    return_type,
                    ..
                } => {
                    self.name(key_range);
                    self.ty(return_type.as_ref());
                }
                ClassMember::Setter {
                    key_range, param, ..
                } => {
                    self.name(key_range);
                    self.params(std::slice::from_ref(param));
                }
                ClassMember::Field {
                    key_range,
                    type_ann,
                    ..
                } => {
                    self.name(key_range);
                    self.ty(Some(type_ann));
                }
            }
        }
    }

    fn interface_members(&mut self, members: &'a [InterfaceMember]) -> Vec<(String, u32)> {
        let mut fields = Vec::new();
        for member in members {
            match member {
                InterfaceMember::Property {
                    key,
                    key_range,
                    type_ann,
                    ..
                } => {
                    fields.push(self.field(*key, key_range));
                    self.ty(Some(type_ann));
                }
                InterfaceMember::Method {
                    key,
                    key_range,
                    type_params,
                    params,
                    return_type,
                    ..
                } => {
                    fields.push(self.field(*key, key_range));
                    self.signature(type_params, params, return_type.as_ref());
                }
                InterfaceMember::Callable {
                    params,
                    return_type,
                    ..
                } => self.signature(&[], params, Some(return_type)),
            }
        }
        fields
    }

    fn expr(&mut self, id: AstId, kind: &'a ExprKind) {
        match kind {
            ExprKind::Object { properties } => self.literal(id, properties),
            ExprKind::Call { type_args, .. } | ExprKind::New { type_args, .. } => {
                self.types(type_args);
            }
            ExprKind::Function {
                type_params,
                params,
                return_type,
                ..
            }
            | ExprKind::Arrow {
                type_params,
                params,
                return_type,
                ..
            } => self.signature(type_params, params, return_type.as_ref()),
            ExprKind::As { type_ann, .. } | ExprKind::Is { type_ann, .. } => {
                self.ty(Some(type_ann));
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
            | ExprKind::Unary { .. }
            | ExprKind::Update { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Logical { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Member { .. }
            | ExprKind::Sequence { .. }
            | ExprKind::Paren { .. }
            | ExprKind::Await { .. }
            | ExprKind::Yield { .. }
            | ExprKind::Spread { .. }
            | ExprKind::Pipeline { .. }
            | ExprKind::Range { .. }
            | ExprKind::NonNull { .. }
            | ExprKind::Try { .. }
            | ExprKind::Match { .. }
            | ExprKind::With { .. }
            | ExprKind::MetaAccess { .. } => {}
        }
    }

    fn literal(&mut self, id: AstId, properties: &'a [ObjectProp]) {
        let mut fields = Vec::new();
        for property in properties {
            if let ObjectProp::Property {
                key: PropKey::Identifier(name) | PropKey::Str(name),
                shorthand,
                range,
                ..
            } = property
            {
                fields.push((name.clone(), range.start.offset));
                if !shorthand {
                    self.keys.push(range.start.offset);
                }
            }
        }
        self.shapes.push(Shape {
            fields,
            form: Form::Literal(id),
        });
    }

    fn ty(&mut self, node: Option<&'a TypeNode>) {
        let Some(node) = node else { return };
        match &node.kind {
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Named(..) => {}
            TypeKind::Array(inner) => self.ty(Some(inner)),
            TypeKind::Union(list) | TypeKind::Tuple(list) | TypeKind::Generic(_, list, ()) => {
                self.types(list);
            }
            TypeKind::Fn((params, ret)) => {
                for param in params {
                    if param.name.is_some() {
                        self.name(&param.range);
                    }
                    self.ty(Some(&param.ty));
                }
                self.ty(Some(ret));
            }
            TypeKind::Record(members) => {
                let fields = self.interface_members(members);
                self.shapes.push(Shape {
                    fields,
                    form: Form::Annotation(node),
                });
            }
            TypeKind::EnumVariant {
                type_args,
                payload_ty,
                ..
            } => {
                self.types(type_args);
                self.ty(Some(payload_ty));
            }
            TypeKind::TypePredicate { target_type, .. } => self.ty(Some(target_type)),
            TypeKind::Interface(never) => match *never {},
        }
    }

    fn types(&mut self, nodes: &'a [TypeNode]) {
        for node in nodes {
            self.ty(Some(node));
        }
    }

    fn type_params(&mut self, params: &'a [TypeParam]) {
        for param in params {
            self.ty(param.constraint.as_ref());
            self.ty(param.default.as_ref());
        }
    }

    fn params(&mut self, params: &'a [Param]) {
        for param in params {
            self.ty(param.type_ann.as_ref());
        }
    }

    fn signature(
        &mut self,
        type_params: &'a [TypeParam],
        params: &'a [Param],
        ret: Option<&'a TypeNode>,
    ) {
        self.type_params(type_params);
        self.params(params);
        self.ty(ret);
    }

    fn declarators(&mut self, declarators: &'a [VarDeclarator]) {
        for declarator in declarators {
            self.ty(declarator.type_ann.as_ref());
        }
    }

    fn name(&mut self, range: &SourceRange) {
        self.names.push(range.start.offset);
    }

    fn field(&mut self, key: Atom, range: &SourceRange) -> (String, u32) {
        self.name(range);
        (self.state.name(key).to_owned(), range.start.offset)
    }
}
