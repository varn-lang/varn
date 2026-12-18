use super::*;

pub(super) fn imported_namespaces(
    exports: &vn_sem::exports::ExportMap,
    hang: &Arc<str>,
    imported: &str,
) -> Vec<vn_sem::bind::NamespaceImport> {
    let mut keys: Vec<&String> = exports.keys().filter(|k| k.contains("::")).collect();
    keys.sort();
    let mut found: Vec<vn_sem::bind::NamespaceImport> = Vec::new();
    for key in keys {
        let Some((root, member)) = key.split_once("::") else {
            continue;
        };
        if imported != vn_core::well_known::WILDCARD_MODULE && imported != root {
            continue;
        }
        let binding: Arc<str> = if imported == vn_core::well_known::WILDCARD_MODULE {
            Arc::from(format!("{hang}::{root}"))
        } else {
            hang.clone()
        };
        let member = vn_sem::bind::NamespaceMember {
            name: Arc::from(member),
            ty: exports.get(key.as_str()).and_then(|symbol| symbol.ty),
        };
        match found.iter_mut().find(|ns| ns.binding == binding) {
            Some(ns) => ns.members.push(member),
            None => found.push(vn_sem::bind::NamespaceImport {
                binding,
                hang: hang.clone(),
                exported: Arc::from(root),
                members: vec![member],
            }),
        }
    }
    found
}

impl<'r> super::super::Binder<'r> {
    pub(super) fn warn_deprecated_import(
        &mut self,
        decl: &ImportDecl,
        spec: &ImportSpecifier,
        resolved: &Symbol,
        imported: &str,
    ) {
        let Some(message) = resolved.deprecated.as_deref() else {
            return;
        };
        let ImportSpecifier::Named { range, .. } = spec else {
            return;
        };
        let text = if message.is_empty() {
            format!("'{imported}' is deprecated")
        } else {
            format!("'{imported}' is deprecated: {message}")
        };
        let mut diagnostic = Diagnostic::warning(ErrorCode::DeprecatedUse, text).with_range(*range);
        if let Some(replacement) = resolved.replaced_by.as_deref() {
            let already_imported = decl.specifiers.iter().any(|other| {
                matches!(other, ImportSpecifier::Named { local, .. }
                    if self.interner.resolve(*local) == replacement)
            });
            let name = SourceRange {
                start: range.start,
                end: SourceLocation::new(
                    range.start.line,
                    range.start.column + imported.chars().count() as u32,
                    range.start.offset + imported.len() as u32,
                ),
            };
            let suggestion =
                Suggestion::new(format!("Import `{replacement}` instead")).with_range(name);
            diagnostic = diagnostic.with_suggestion(if already_imported {
                suggestion
            } else {
                suggestion.replace(replacement)
            });
        }
        self.emit(diagnostic);
    }

    pub(in super::super) fn adopt_extensions(
        &mut self,
        exports: &vn_sem::exports::ExportMap,
        origin: Option<&str>,
    ) {
        self.extensions.absorb(&exports.extensions);
        let origin_atom = origin.map(|o| self.intern_local(o));
        let mangled: Vec<Arc<str>> = exports.extensions.all_mangled();
        for name in mangled {
            let Some(exported) = exports.get(name.as_ref()) else {
                continue;
            };
            let local = self.intern_local(&name);
            let mut sym = exported.clone();
            sym.name = local;
            sym.origin_module = sym.origin_module.or(origin_atom);
            if let (Some(ty), Some(origin)) = (&mut sym.ty, &sym.origin_module) {
                let table = &mut *std::sync::Arc::make_mut(&mut self.ty_table);
                *ty = ty.with_origin(*origin, table);
            }
            self.define(local, sym);
        }
    }

    pub(in super::super) fn bind_export(&mut self, e: &ExportDecl) {
        match e {
            ExportDecl::Decl { declaration, .. } => {
                self.bind_decl(declaration);
            }

            ExportDecl::Named { source, .. } => {
                if let Some(source) = source
                    && self.check_reexport_layer(*source, e.range())
                {
                    self.record_reexport_dep(*source);
                }
            }
            ExportDecl::All { source, .. } => {
                if self.check_reexport_layer(*source, e.range()) {
                    self.record_reexport_dep(*source);
                }
            }
        }
    }

    pub(super) fn check_reexport_layer(
        &mut self,
        source: vn_core::Atom,
        range: &vn_core::SourceRange,
    ) -> bool {
        use vn_modules::layer::{check_import, check_resolved_import};
        let source_str = self.interner.resolve(source).to_string();
        let from = self.resolver.library().layer_of_file(&self.source_file);
        if let Err(message) = check_import(from, &source_str) {
            self.emit(Diagnostic::error(ErrorCode::InvalidImportPath, message).with_range(*range));
            return false;
        }
        if source_str.starts_with('.') || source_str.starts_with('/') {
            let base_path = std::path::Path::new(self.source_file.as_ref())
                .parent()
                .unwrap_or(std::path::Path::new("."));
            let joined = base_path.join(&source_str);
            let resolved = vn_modules::canonical_or_original(&joined);
            if let Err(message) = vn_modules::contain::check_within_root(base_path, &resolved) {
                self.emit(
                    Diagnostic::error(ErrorCode::InvalidImportPath, message).with_range(*range),
                );
                return false;
            }
            if let Err(message) = check_resolved_import(
                from,
                self.resolver.library().layer_of_file(&resolved),
                &source_str,
            ) {
                self.emit(
                    Diagnostic::error(ErrorCode::InvalidImportPath, message).with_range(*range),
                );
                return false;
            }
        }
        true
    }

    pub(super) fn record_reexport_dep(&mut self, source: vn_core::Atom) {
        let spec = self.interner.resolve(source).to_string();
        let dep = if self.resolver.library().is_known_module(&spec) {
            Some(spec)
        } else {
            let base = std::path::Path::new(self.source_file.as_ref())
                .parent()
                .unwrap_or(std::path::Path::new("."));
            self.resolver.resolve_specifier(base, &spec)
        };
        if let Some(dep) = dep {
            self.deps.push(Arc::from(dep));
        }
    }
}
