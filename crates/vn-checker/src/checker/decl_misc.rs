use super::recorder::Recorder;
use super::Checker;
use std::sync::Arc;
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(super) fn check_extension(
        &mut self,
        rec: &mut Recorder,
        ext: &vn_core::ast::ExtensionDecl,
        bind: &BindResult,
    ) {
        let outer_scope = self.cursor.current_scope;
        if let Some(type_scope) = self.next_child_scope(bind) {
            self.cursor.current_scope = type_scope;
            self.record_scope_span(
                rec,
                ext.range.start.offset,
                ext.range.end.offset,
                type_scope,
            );
        }
        let mut injected: Vec<Arc<str>> = Vec::new();
        for tp in &ext.type_params {
            let name: Arc<str> = Arc::from(bind.interner.resolve(tp.name));
            if self.generics.active_type_params.insert(name.clone()) {
                injected.push(name);
            }
        }
        let ext_self_ty = self.resolve_type_node_cached(&ext.target, bind);
        let ext_class_name = match self.ty_table.get(ext_self_ty.0) {
            TypeKind::Named(n, _) | TypeKind::Generic(n, _, _) => {
                Some(self.resolve_bind_atom(bind, n))
            }

            TypeKind::Primitive(p)
                if !matches!(
                    p,
                    vn_core::LangPrimitive::Unknown | vn_core::LangPrimitive::Error
                ) =>
            {
                Some(p.name().into())
            }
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
            | TypeKind::TypePredicate { .. } => None,
        };
        let saved_class = self.cursor.current_class.replace(
            ext_class_name.unwrap_or_else(|| Arc::from(vn_core::TokenKind::Placeholder.as_str())),
        );
        let saved_self = self.cursor.extension_self.replace(ext_self_ty);

        for member in &ext.members {
            let saved_expected = self.cursor.expected_return_type.take();
            match member {
                vn_core::ast::ExtensionMember::Method(method) => {
                    self.record_extension_member(
                        rec,
                        method.id_at.offset,
                        method.id,
                        vn_sem::semantic_info::ResolvedMemberKind::ExtensionMethod,
                        &ext_self_ty,
                        bind,
                    );
                    for tp in &method.type_params {
                        let name: Arc<str> = Arc::from(bind.interner.resolve(tp.name));
                        if self.generics.active_type_params.insert(name.clone()) {
                            injected.push(name);
                        }
                    }
                    self.cursor.expected_return_type = method.return_type.as_ref().map(|rt| {
                        self.body_return_expectation(
                            rt,
                            method.modifiers.is_async,
                            method.modifiers.is_generator,
                            bind,
                        )
                    });
                    let saved_scope = self.cursor.current_scope;
                    if let Some(m_scope) = self.next_child_scope(bind) {
                        self.cursor.current_scope = m_scope;
                        let name_end =
                            method.id_at.offset + bind.interner.resolve(method.id).len() as u32;
                        self.record_scope_span(rec, name_end, method.range.end.offset, m_scope);
                    }
                    self.check_param_defaults(rec, &method.params, bind);
                    self.in_function_body(
                        bind,
                        method.modifiers.is_async,
                        method.modifiers.is_generator,
                        |c| c.check_stmt(rec, method.body, bind),
                    );
                    self.cursor.current_scope = saved_scope;
                }
                vn_core::ast::ExtensionMember::Getter {
                    key,
                    return_type,
                    body,
                    key_range,
                    range,
                    ..
                } => {
                    self.record_extension_member(
                        rec,
                        key_range.start.offset,
                        *key,
                        vn_sem::semantic_info::ResolvedMemberKind::ExtensionProperty,
                        &ext_self_ty,
                        bind,
                    );
                    let body = *body;
                    self.cursor.expected_return_type = return_type
                        .as_ref()
                        .map(|rt| self.resolve_type_node_cached(rt, bind));
                    let saved_scope = self.cursor.current_scope;
                    if let Some(m_scope) = self.next_child_scope(bind) {
                        self.cursor.current_scope = m_scope;
                        self.record_scope_span(
                            rec,
                            key_range.end.offset,
                            range.end.offset,
                            m_scope,
                        );
                    }
                    self.in_function_body(bind, false, false, |c| c.check_stmt(rec, body, bind));
                    self.cursor.current_scope = saved_scope;
                }
                vn_core::ast::ExtensionMember::Setter {
                    key,
                    body,
                    key_range,
                    range,
                    ..
                } => {
                    self.record_extension_member(
                        rec,
                        key_range.start.offset,
                        *key,
                        vn_sem::semantic_info::ResolvedMemberKind::ExtensionProperty,
                        &ext_self_ty,
                        bind,
                    );
                    let body = *body;
                    self.cursor.expected_return_type = Some(Type::Void);
                    let saved_scope = self.cursor.current_scope;
                    if let Some(m_scope) = self.next_child_scope(bind) {
                        self.cursor.current_scope = m_scope;
                        self.record_scope_span(
                            rec,
                            key_range.end.offset,
                            range.end.offset,
                            m_scope,
                        );
                    }
                    self.in_function_body(bind, false, false, |c| c.check_stmt(rec, body, bind));
                    self.cursor.current_scope = saved_scope;
                }
            }
            self.cursor.expected_return_type = saved_expected;
        }

        for name in injected {
            self.generics.active_type_params.remove(name.as_ref());
        }
        self.cursor.current_scope = outer_scope;
        self.cursor.current_class = saved_class;
        self.cursor.extension_self = saved_self;
    }

    fn record_extension_member(
        &mut self,
        rec: &mut Recorder,
        offset: u32,
        name: vn_core::Atom,
        member_kind: vn_sem::semantic_info::ResolvedMemberKind,
        receiver: &Type,
        bind: &BindResult,
    ) {
        if !rec.enabled {
            return;
        }
        let name = bind.interner.resolve(name);
        let Some((member_ty, _)) = self.find_member_info(receiver, name, bind) else {
            return;
        };
        rec.member_resolutions.insert(
            offset,
            vn_sem::semantic_info::MemberResolution {
                receiver_ty: *receiver,
                member_name: Arc::from(name),
                member_kind,
                member_ty,
                origin_module: None,
                def_range: None,
            },
        );
    }

    pub(super) fn check_export(
        &mut self,
        rec: &mut Recorder,
        e: &vn_core::ast::ExportDecl,
        bind: &BindResult,
    ) {
        self.reject_mutable_export(e, bind);
        match e {
            vn_core::ast::ExportDecl::Decl { declaration, .. } => {
                self.cursor.exporting = true;
                self.check_decl(rec, declaration, bind);
                self.cursor.exporting = false;
            }
            vn_core::ast::ExportDecl::Named {
                specifiers,
                source: None,
                ..
            } => self.check_local_export_names(specifiers, bind),
            vn_core::ast::ExportDecl::Named {
                source: Some(_), ..
            }
            | vn_core::ast::ExportDecl::All { .. } => {}
        }
    }

    fn check_local_export_names(
        &mut self,
        specifiers: &[vn_core::ast::ExportSpecifier],
        bind: &BindResult,
    ) {
        let scope = bind.scopes.get(self.cursor.current_scope);
        let mut exported: Vec<vn_core::Atom> = Vec::new();
        for specifier in specifiers {
            let local = bind.interner.resolve(specifier.local);
            if scope.resolve(specifier.local, &bind.scopes).is_none() && !bind.declares_type(local)
            {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::UnknownSymbol,
                        format!("cannot export '{local}': nothing with that name is declared in this module"),
                    )
                    .with_range(specifier.range),
                );
            }
            if exported.contains(&specifier.exported) {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::DuplicateDeclaration,
                        format!(
                            "'{}' is exported twice",
                            bind.interner.resolve(specifier.exported)
                        ),
                    )
                    .with_range(specifier.range),
                );
            }
            exported.push(specifier.exported);
        }
    }
}
