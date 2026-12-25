use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{Decl, ExportDecl, ExprId, ExprKind, VarKind};
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::symbol::SymbolKind;
use vn_sem::types::Type;

const fn type_only(kind: SymbolKind) -> Option<&'static str> {
    match kind {
        SymbolKind::Enum => Some("an enum is a type, not a value: name one of its variants"),
        SymbolKind::Interface => {
            Some("an interface is a type, not a value: it has no representation at runtime")
        }
        SymbolKind::TypeAlias => {
            Some("a type alias is a type, not a value: convert with `value as T`")
        }
        SymbolKind::TypeParameter => {
            Some("a type parameter is a type, not a value: convert with `value as T`")
        }
        SymbolKind::Var
        | SymbolKind::Let
        | SymbolKind::Const
        | SymbolKind::Function
        | SymbolKind::Class
        | SymbolKind::Parameter
        | SymbolKind::Property
        | SymbolKind::Method
        | SymbolKind::Namespace
        | SymbolKind::Extension
        | SymbolKind::EnumMember => None,
    }
}

impl<'r> Checker<'r> {
    pub(super) fn require_namespace_member_use(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        bind: &BindResult,
    ) {
        let is_base = self.narrow.namespace_bases.remove(&expr);
        if let Some(kind) = self.named_kind(rec, expr, bind)
            && let Some(message) = type_only(kind)
            && !(is_base && kind == SymbolKind::Enum)
        {
            self.emit(
                Diagnostic::error(ErrorCode::TypeAsValue, message)
                    .with_range(self.ast_arena.expr(expr).range),
            );
            return;
        }
        if is_base {
            return;
        }
        if !self.denotes_namespace(rec, expr, bind) {
            return;
        }
        self.emit(
            Diagnostic::error(
                ErrorCode::NamespaceAsValue,
                "a namespace is a scope, not a value: name one of its members",
            )
            .with_range(self.ast_arena.expr(expr).range),
        );
    }

    pub(in super::super) fn namespaced_class(
        &mut self,
        rec: &mut Recorder,
        object: ExprId,
        namespace: &Type,
        member: &str,
        bind: &BindResult,
    ) -> Option<Type> {
        if !self.denotes_namespace(rec, object, bind) {
            return None;
        }
        if self.namespaced_kind(namespace, member, bind)? != SymbolKind::Class {
            return None;
        }
        let instance = self.find_declared_member(namespace, member, bind)?.0;
        Some(Type::builtin(
            vn_core::BuiltinType::Class,
            vec![instance],
            &mut *std::sync::Arc::make_mut(&mut self.ty_table),
        ))
    }

    fn namespaced_kind(
        &self,
        namespace: &Type,
        member: &str,
        bind: &BindResult,
    ) -> Option<SymbolKind> {
        use vn_sem::types::{ClassMemberKind, DeclKind, TypeContext};
        let TypeKind::Named(name, origin) = self.ty_table.get(namespace.0) else {
            return None;
        };
        let name = self.resolve_bind_atom(bind, name);
        let origin = origin.map(|o| self.resolve_bind_atom(bind, o));
        if name.as_ref() == vn_core::well_known::WILDCARD_MODULE {
            let exports = self.resolver.exports_of(origin.as_deref()?);
            return exports.get(member).map(|symbol| symbol.kind);
        }
        vn_sem::bind::BindView::new(bind, self.resolver)
            .type_members(DeclKind::Namespace, &name, origin.as_deref())?
            .iter()
            .filter(|held| held.name.as_ref() == member)
            .find_map(|held| match held.kind {
                ClassMemberKind::Type(DeclKind::Class) => Some(SymbolKind::Class),
                ClassMemberKind::Type(DeclKind::Enum) => Some(SymbolKind::Enum),
                ClassMemberKind::Type(DeclKind::Interface) => Some(SymbolKind::Interface),
                ClassMemberKind::Type(DeclKind::Namespace) => Some(SymbolKind::Namespace),
                ClassMemberKind::Constructor
                | ClassMemberKind::Method
                | ClassMemberKind::Function
                | ClassMemberKind::Variable
                | ClassMemberKind::Property
                | ClassMemberKind::Getter
                | ClassMemberKind::Setter => None,
            })
    }

    pub(crate) fn denotes_enum(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        bind: &BindResult,
    ) -> bool {
        self.named_kind(rec, expr, bind) == Some(SymbolKind::Enum)
    }

    pub(crate) fn names_only_a_type(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        bind: &BindResult,
    ) -> bool {
        self.named_kind(rec, expr, bind)
            .is_some_and(|kind| type_only(kind).is_some())
    }

    fn named_kind(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        bind: &BindResult,
    ) -> Option<SymbolKind> {
        let node = self.ast_arena.expr(expr);
        if let ExprKind::Identifier { name } = node.kind {
            return bind
                .scopes
                .get(self.cursor.current_scope)
                .resolve(name, &bind.scopes)
                .map(|id| bind.arena.get(id).kind);
        }
        let ExprKind::Member {
            object,
            property,
            computed: false,
            ..
        } = node.kind
        else {
            return None;
        };
        if !self.denotes_namespace(rec, object, bind) {
            return None;
        }
        let namespace = self.infer_type(rec, object, bind);
        let member = self.property_name(property, bind)?;
        self.namespaced_kind(&namespace, member.as_str(), bind)
    }

    pub(crate) fn denotes_namespace(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        bind: &BindResult,
    ) -> bool {
        use vn_sem::types::TypeContext;
        if let ExprKind::Identifier { name } = &self.ast_arena.expr(expr).kind {
            let scope = bind.scopes.get(self.cursor.current_scope);
            return scope
                .resolve(*name, &bind.scopes)
                .is_some_and(|id| bind.arena.get(id).kind == SymbolKind::Namespace);
        }
        let ExprKind::Member {
            object,
            computed: false,
            ..
        } = &self.ast_arena.expr(expr).kind
        else {
            return false;
        };
        let object = *object;
        if !self.denotes_namespace(rec, object, bind) {
            return false;
        }
        let ty = self.infer_type(rec, expr, bind);
        let TypeKind::Named(name, origin) = self.ty_table.get(ty.0) else {
            return false;
        };
        let name = self.resolve_bind_atom(bind, name);
        let origin = origin.map(|o| self.resolve_bind_atom(bind, o));
        let view = vn_sem::bind::BindView::new(bind, self.resolver);
        view.type_members(vn_sem::types::DeclKind::Namespace, &name, origin.as_deref())
            .is_some()
            && view
                .type_members(vn_sem::types::DeclKind::Class, &name, origin.as_deref())
                .is_none()
            && view
                .type_members(vn_sem::types::DeclKind::Enum, &name, origin.as_deref())
                .is_none()
    }

    pub(crate) fn reject_mutable_export(&mut self, export: &ExportDecl, bind: &BindResult) {
        let message = "an exported binding is constant: export a 'const', \
                       and change shared state through a function";
        match export {
            ExportDecl::Decl { declaration, .. } => {
                if let Decl::Variable(v) = declaration.as_ref()
                    && v.kind == VarKind::Let
                {
                    self.emit(
                        Diagnostic::error(ErrorCode::MutableExport, message).with_range(v.range),
                    );
                }
            }
            ExportDecl::Named {
                specifiers,
                source: None,
                ..
            } => {
                let scope = bind.scopes.get(self.cursor.current_scope);
                let mutable: Vec<_> = specifiers
                    .iter()
                    .filter(|spec| {
                        scope.resolve(spec.local, &bind.scopes).is_some_and(|id| {
                            let sym = bind.arena.get(id);
                            sym.origin_module.is_none()
                                && matches!(sym.kind, SymbolKind::Let | SymbolKind::Var)
                        })
                    })
                    .map(|spec| spec.range)
                    .collect();
                for range in mutable {
                    self.emit(
                        Diagnostic::error(ErrorCode::MutableExport, message).with_range(range),
                    );
                }
            }
            ExportDecl::Named { .. } | ExportDecl::All { .. } => {}
        }
    }
}
