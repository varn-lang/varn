use crate::checker::Checker;
use std::sync::Arc;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::source::SourceRange;
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::{BindResult, TypeContext};
use vn_sem::symbol::SymbolKind;
use vn_sem::types::{ClassMemberInfo, ClassMemberKind, Type};

impl<'r> Checker<'r> {
    pub(super) fn check_member_side(
        &mut self,
        object: ExprId,
        owner: &Type,
        member: &str,
        range: &SourceRange,
        bind: &BindResult,
    ) {
        if matches!(self.ast_arena.expr(object).kind, ExprKind::Super) {
            return;
        }
        let through_class = owner.builtin_of(&self.ty_table) == Some(vn_core::BuiltinType::Class);
        let owner = if through_class {
            owner.builtin_arg(0, &self.ty_table)
        } else {
            *owner
        };
        let (name, origin) = match self.ty_table.get(owner.0) {
            TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin) => (
                self.resolve_bind_atom(bind, name),
                origin.map(|o| self.resolve_bind_atom(bind, o)),
            ),
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => return,
        };
        let scope = bind.scopes.get(self.cursor.current_scope);
        let kind_of = |atom| {
            scope
                .resolve(atom, &bind.scopes)
                .map(|sid| bind.arena.get(sid).kind)
        };
        if bind.interner.get(&name).and_then(kind_of) != Some(SymbolKind::Class) {
            return;
        }
        let Some(members) = vn_sem::bind::BindView::new(bind, self.resolver).type_members(
            vn_sem::types::DeclKind::Class,
            &name,
            origin.as_deref(),
        ) else {
            return;
        };
        if through_class
            && let Some(declared) = members
                .iter()
                .find(|m| m.name.as_ref() == member && m.is_static)
        {
            self.reject_inherited_static(&name, declared, range, bind);
        }
        let mut sides = members
            .iter()
            .filter(|m| m.name.as_ref() == member && m.kind != ClassMemberKind::Constructor)
            .map(|m| m.is_static);
        let Some(is_static) = sides.next() else {
            return;
        };
        if sides.any(|other| other != is_static) || is_static == through_class {
            return;
        }
        let message = if is_static {
            format!("'{member}' is static: reach it through the class, as '{name}.{member}'")
        } else {
            format!("'{member}' belongs to an instance of '{name}', not to the class itself")
        };
        self.emit(Diagnostic::error(ErrorCode::StaticMemberOnInstance, message).with_range(*range));
    }
    pub(super) fn inheriting_declarer(
        &self,
        class: &str,
        declared: &ClassMemberInfo,
        bind: &BindResult,
    ) -> Option<Arc<str>> {
        let same_declaration = |other: &ClassMemberInfo| {
            other.name == declared.name
                && other.is_static == declared.is_static
                && other.offset == declared.offset
                && other.line == declared.line
                && other.col == declared.col
                && other.symbol_id == declared.symbol_id
        };
        let mut owner: Option<Arc<str>> = None;
        let mut current = bind.class_parents.get(class);
        while let Some(parent) = current {
            let members = vn_sem::bind::BindView::new(bind, self.resolver).type_members(
                vn_sem::types::DeclKind::Class,
                &parent.name,
                parent.origin.as_deref(),
            )?;
            if !members.iter().any(same_declaration) {
                break;
            }
            owner = Some(parent.name.clone());
            current = bind.class_parents.get(parent.name.as_ref());
        }
        owner
    }

    fn reject_inherited_static(
        &mut self,
        class: &str,
        declared: &ClassMemberInfo,
        range: &SourceRange,
        bind: &BindResult,
    ) {
        let Some(owner) = self.inheriting_declarer(class, declared, bind) else {
            return;
        };
        let member = &declared.name;
        self.emit(
            Diagnostic::error(
                ErrorCode::StaticNotInherited,
                format!(
                    "'{member}' is a static of '{owner}', not of '{class}': statics are not inherited, write '{owner}.{member}'"
                ),
            )
            .with_range(*range),
        );
    }

    pub(super) fn note_inherited_read(
        &mut self,
        rec: &mut crate::checker::recorder::Recorder,
        property: ExprId,
        bind: &BindResult,
    ) {
        let ExprKind::Identifier { name } = &self.ast_arena.expr(property).kind else {
            return;
        };
        let member = bind.interner.resolve(*name);
        let Some(parent) = self
            .cursor
            .current_class
            .as_ref()
            .and_then(|class| bind.class_parents.get(class.as_ref()))
        else {
            return;
        };
        let Some(members) = vn_sem::bind::BindView::new(bind, self.resolver).type_members(
            vn_sem::types::DeclKind::Class,
            &parent.name,
            parent.origin.as_deref(),
        ) else {
            return;
        };
        let has = |kind: ClassMemberKind| {
            members
                .iter()
                .any(|m| m.name.as_ref() == member && m.kind == kind && !m.is_static)
        };
        let at = self.ast_arena.expr(property).range.start.offset;
        if has(ClassMemberKind::Getter) {
            rec.desugar.inherited_getters.insert(at);
        } else if has(ClassMemberKind::Property) || has(ClassMemberKind::Variable) {
            rec.desugar.inherited_fields.insert(at);
        }
    }

    pub(super) fn check_accessor_side(
        &mut self,
        owner: &Type,
        member: &str,
        writing: bool,
        range: &SourceRange,
        bind: &BindResult,
    ) {
        let owner = owner.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        let (TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin)) =
            self.ty_table.get(owner.0)
        else {
            return;
        };
        let name = self.resolve_bind_atom(bind, name);
        let origin = origin.map(|o| self.resolve_bind_atom(bind, o));
        let Some(members) = vn_sem::bind::BindView::new(bind, self.resolver).type_members(
            vn_sem::types::DeclKind::Class,
            &name,
            origin.as_deref(),
        ) else {
            return;
        };
        let has = |kind: ClassMemberKind| {
            members
                .iter()
                .any(|m| m.name.as_ref() == member && m.kind == kind)
        };
        let (getter, setter) = (has(ClassMemberKind::Getter), has(ClassMemberKind::Setter));
        let stored = has(ClassMemberKind::Property) || has(ClassMemberKind::Variable);
        let message = match (writing, getter, setter, stored) {
            (true, true, false, false) => {
                format!("cannot assign to '{member}': it has a getter and no setter")
            }
            (false, false, true, false) => {
                format!("cannot read '{member}': it has a setter and no getter")
            }
            (true, _, _, _) | (false, _, _, _) => return,
        };
        self.emit(Diagnostic::error(ErrorCode::NotAssignable, message).with_range(*range));
    }
    pub(super) fn emit_immutable_field(
        &mut self,
        range: vn_core::SourceRange,
        owner: &Type,
        field: &str,
        bind: &BindResult,
    ) {
        let mut diagnostic = Diagnostic::error(
            ErrorCode::NotAssignable,
            format!("cannot assign to field '{field}': it is not declared `mut`"),
        )
        .with_range(range);
        if let Some((file, site)) = self.field_declaration(owner, field, bind) {
            diagnostic = diagnostic.with_related("the field is declared here", file, site);
        }
        self.emit(diagnostic);
    }

    fn field_declaration(
        &mut self,
        owner: &Type,
        field: &str,
        bind: &BindResult,
    ) -> Option<(Arc<str>, vn_core::SourceRange)> {
        let owner = owner.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        let (name, origin) = match self.ty_table.get(owner.0) {
            TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin) => (
                self.resolve_bind_atom(bind, name),
                origin.map(|o| self.resolve_bind_atom(bind, o)),
            ),
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => return None,
        };
        let view = vn_sem::bind::BindView::new(bind, self.resolver);
        let mut current = (name, origin);
        for _ in 0..64 {
            let (name, origin) = &current;
            if let Some(member) = [
                vn_sem::types::DeclKind::Class,
                vn_sem::types::DeclKind::Enum,
            ]
            .into_iter()
            .find_map(|kind| view.type_members(kind, name, origin.as_deref()))
            .and_then(|members| {
                    members
                        .iter()
                        .find(|m| m.name.as_ref() == field)
                        .cloned()
                })
            {
                let at = vn_core::source::SourceLocation::new(
                    member.line + 1,
                    member.col,
                    member.offset,
                );
                let file = origin
                    .as_deref()
                    .map_or_else(|| self.source_file.clone(), Arc::from);
                return Some((file, vn_core::SourceRange::new(at, at)));
            }
            let parent = view.class_parent(name, origin.as_deref())?;
            current = (parent.name, parent.origin.or_else(|| origin.clone()));
        }
        None
    }

    pub(super) fn declared_readonly(
        &mut self,
        owner: &Type,
        member: &str,
        bind: &BindResult,
    ) -> bool {
        let owner = owner.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        let (name, origin) = match self.ty_table.get(owner.0) {
            TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin) => (
                self.resolve_bind_atom(bind, name),
                origin.map(|o| self.resolve_bind_atom(bind, o)),
            ),
            TypeKind::Array(_)
            | TypeKind::Tuple(_)
            | TypeKind::Primitive(vn_core::LangPrimitive::Str) => {
                return member == vn_core::MemberKey::Length.name();
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Union(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => return false,
        };
        let view = vn_sem::bind::BindView::new(bind, self.resolver);
        view.type_members(vn_sem::types::DeclKind::Interface, &name, origin.as_deref())
            .is_some_and(|members| {
                members
                    .iter()
                    .any(|m| m.name.as_ref() == member && m.is_readonly)
            })
    }
}
