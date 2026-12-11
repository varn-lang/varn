use std::path::Path;
use std::sync::Arc;
use vn_core::ast::{AstArena, Decl, ExportDecl, Pattern, StmtId, StmtKind};
use vn_core::Atom;
use vn_sem::bind::BindResult;
use vn_sem::exports::ExportMap;
use vn_sem::symbol::{Symbol, SymbolKind};
use vn_sem::types::Type;

fn intern_origin(out: &mut ExportMap, s: &str) -> Atom {
    Arc::make_mut(&mut out.table).intern_name(s)
}

fn adopt_exports(out: &mut ExportMap, from: &ExportMap) {
    Arc::make_mut(&mut out.table).absorb(&from.table);
    out.extensions.absorb(&from.extensions);
}

fn export_extension(
    bind: &BindResult,
    ext: &vn_core::ast::ExtensionDecl,
    abs_path: &str,
    out: &mut ExportMap,
) {
    let Some(label) = vn_sem::bind::extension_label(
        ext.target.id,
        &bind.annotation_types,
        &bind.ty_table,
        &bind.interner,
    ) else {
        return;
    };
    let Some(pattern) = bind
        .annotation_types
        .get(&ext.target.id)
        .and_then(|receiver| {
            vn_sem::bind::extension_pattern(ext, *receiver, &bind.ty_table, &bind.interner)
        })
    else {
        return;
    };
    let Some(head) = pattern.head() else {
        return;
    };
    for name in vn_sem::bind::extension_names(ext, &label, &bind.interner) {
        let Some(sym) = lookup_global(bind, &name.mangled) else {
            continue;
        };
        let mut exported = sym.clone();
        exported.origin_module = Some(intern_origin(out, abs_path));
        out.insert(name.mangled.to_string(), exported);
        let candidate = vn_sem::bind::ExtensionCandidate {
            mangled: name.mangled.clone(),
            pattern: pattern.clone(),
        };
        let _ = out
            .extensions
            .record(name.kind, &head, &name.member, candidate);
        if bind.extensions.forwarded.contains(&name.mangled) {
            out.extensions.forwarded.insert(name.mangled.clone());
        }
    }
}

fn rehome_to_declaring_module(
    resolver: &dyn vn_sem::resolver::ImportResolver,
    bind: &BindResult,
    visiting: &mut Vec<String>,
    sym: &Symbol,
    out: &mut ExportMap,
) -> Option<Symbol> {
    let text = |a: Atom| {
        bind.interner
            .try_resolve(a)
            .or_else(|| out.table.name(a))
            .map(str::to_owned)
    };
    let origin = text(sym.origin_module?)?;
    let original = text(sym.original_name?)?;
    if origin == bind.source_file.as_ref() {
        return None;
    }
    let map = if resolver.library().is_known_module(&origin) {
        resolver.stdlib_exports(&origin)
    } else {
        resolver.module_exports(&origin, visiting)
    };
    let found = map.get(&original).cloned();
    if found.is_some() {
        adopt_exports(out, &map);
    }
    found
}

fn origin_text(bind: &BindResult, out: &ExportMap, atom: Option<Atom>, fallback: &str) -> String {
    atom.and_then(|a| {
        bind.interner
            .try_resolve(a)
            .or_else(|| out.table.name(a))
            .map(str::to_owned)
    })
    .unwrap_or_else(|| fallback.to_owned())
}

fn export_struct_link(
    bind: &BindResult,
    decl: &Decl,
    namespace: Option<&str>,
    abs_path: &str,
    out: &mut ExportMap,
) {
    let declared = if let Decl::Export(ExportDecl::Decl { declaration, .. }) = decl {
        declaration.as_ref()
    } else {
        decl
    };
    let scoped = |name: Atom| {
        let name = bind.interner.resolve(name);
        namespace.map_or_else(|| name.to_owned(), |outer| format!("{outer}::{name}"))
    };
    if let Decl::Namespace(ns) = declared {
        let path = scoped(ns.id);
        for member in &ns.body {
            export_struct_link(bind, member, Some(&path), abs_path, out);
        }
        return;
    }
    let Decl::Class(class) = declared else {
        return;
    };
    let Some(id) = class.id.filter(|_| class.is_struct) else {
        return;
    };
    let origin = intern_origin(out, abs_path);
    let mut linked = lookup_global(bind, &scoped(id))
        .cloned()
        .unwrap_or_else(|| Symbol::new(SymbolKind::Class, id, 0));
    linked.origin_module = Some(origin);
    out.insert(vn_core::linked_names::struct_export(&scoped(id)), linked);
}

pub(super) fn collect_exports(
    resolver: &dyn vn_sem::resolver::ImportResolver,
    stmts: &[StmtId],
    ast_arena: &AstArena,
    bind: &BindResult,
    abs_path: &str,
    base_dir: &Path,
    visiting: &mut Vec<String>,
    out: &mut ExportMap,
) {
    for &stmt_id in stmts {
        let StmtKind::Decl(decl) = &ast_arena.stmt(stmt_id).kind else {
            continue;
        };
        if !vn_core::ModuleKind::Runtime.owns(abs_path) {
            export_struct_link(bind, decl, None, abs_path, out);
        }
        let Decl::Export(e) = decl.as_ref() else {
            continue;
        };

        match e {
            ExportDecl::Decl { declaration, .. } => {
                for name in decl_export_names(declaration) {
                    let name_str = bind.interner.resolve(name);
                    if let Some(sym) = lookup_global(bind, name_str) {
                        let mut s = sym.clone();
                        s.origin_module = Some(intern_origin(out, abs_path));
                        out.insert(name_str.to_string(), s);
                    }
                }
                if let Decl::Namespace(ns) = declaration.as_ref() {
                    let name = bind.interner.resolve(ns.id);
                    crate::resolver::namespace_exports::export_declared(
                        bind, name, name, abs_path, out,
                    );
                }
                if let Decl::Extension(ext) = declaration.as_ref() {
                    export_extension(bind, ext, abs_path, out);
                }
            }
            ExportDecl::Named {
                specifiers,
                source: None,
                ..
            } => {
                for spec in specifiers {
                    let local_name = bind.interner.resolve(spec.local);
                    let exported_name = bind.interner.resolve(spec.exported);
                    if let Some(sym) = lookup_global(bind, local_name) {
                        let mut s = rehome_to_declaring_module(resolver, bind, visiting, sym, out)
                            .unwrap_or_else(|| sym.clone());
                        s.name = spec.exported;
                        let declared_here = s.origin_module.is_none();
                        s.origin_module = s
                            .origin_module
                            .take()
                            .or_else(|| Some(intern_origin(out, abs_path)));
                        out.insert(exported_name.to_string(), s);
                        if declared_here {
                            crate::resolver::namespace_exports::export_declared(
                                bind,
                                local_name,
                                exported_name,
                                abs_path,
                                out,
                            );
                        }
                        let carried: Vec<(Arc<str>, Vec<vn_sem::bind::NamespaceMember>)> = bind
                            .namespace_imports
                            .iter()
                            .filter(|ns| ns.binding.as_ref() == local_name)
                            .map(|ns| (ns.exported.clone(), ns.members.clone()))
                            .collect();
                        for (root, members) in carried {
                            crate::resolver::namespace_exports::carry_imported(
                                bind,
                                sym,
                                &root,
                                &members,
                                exported_name,
                                out,
                            );
                        }
                    }
                }
            }
            ExportDecl::Named {
                specifiers,
                source: Some(src),
                ..
            } => {
                let src_str = bind.interner.resolve(*src);
                let src_exports = if resolver.library().is_known_module(src_str) {
                    resolver.stdlib_exports(src_str)
                } else {
                    let src_abs = vn_binder::paths::resolve_relative(resolver, base_dir, src_str);
                    resolver.record_dep(abs_path, &src_abs);
                    resolver.module_exports(&src_abs, visiting)
                };
                adopt_exports(out, &src_exports);
                for spec in specifiers {
                    let local_name = bind.interner.resolve(spec.local);
                    let exported_name = bind.interner.resolve(spec.exported);
                    if let Some(sym) = src_exports.get(local_name) {
                        let mut s = rehome_to_declaring_module(resolver, bind, visiting, sym, out)
                            .unwrap_or_else(|| sym.clone());
                        s.name = spec.exported;
                        s.re_export_path.push(intern_origin(out, abs_path));
                        out.insert(exported_name.to_string(), s);
                        crate::resolver::namespace_exports::forward(
                            &src_exports,
                            local_name,
                            exported_name,
                            out,
                        );
                    }
                }
            }
            ExportDecl::All {
                source,
                alias: None,
                ..
            } => {
                let source_str = bind.interner.resolve(*source);
                let src_exports = if resolver.library().is_known_module(source_str) {
                    resolver.stdlib_exports(source_str)
                } else {
                    let src_abs =
                        vn_binder::paths::resolve_relative(resolver, base_dir, source_str);
                    resolver.record_dep(abs_path, &src_abs);
                    resolver.module_exports(&src_abs, visiting)
                };
                adopt_exports(out, &src_exports);
                let mut sorted_names: Vec<String> = src_exports.keys().cloned().collect();
                sorted_names.sort();
                sorted_names.retain(|name| !vn_core::linked_names::is_struct_link(name));
                for name in sorted_names {
                    if let Some(kept) = out.get(&name) {
                        let kept_from = origin_text(bind, out, kept.origin_module, abs_path);
                        let dropped_from = src_exports
                            .get(&name)
                            .map(|s| origin_text(bind, out, s.origin_module, source_str))
                            .unwrap_or_else(|| source_str.to_owned());
                        out.record_collision(name.clone(), kept_from, dropped_from);
                        continue;
                    }
                    let sym = src_exports.get(&name).expect("sorted export key missing");
                    let mut s = rehome_to_declaring_module(resolver, bind, visiting, sym, out)
                        .unwrap_or_else(|| sym.clone());
                    s.re_export_path.push(intern_origin(out, abs_path));
                    out.insert(name.clone(), s);
                }
            }
            ExportDecl::All {
                source,
                alias: Some(ns),
                ..
            } => {
                let source_str = bind.interner.resolve(*source);
                let ns_str = bind.interner.resolve(*ns);
                let src_abs = if resolver.library().is_known_module(source_str) {
                    source_str.to_string()
                } else {
                    let src_abs =
                        vn_binder::paths::resolve_relative(resolver, base_dir, source_str);
                    resolver.record_dep(abs_path, &src_abs);
                    src_abs
                };
                let src_exports = if resolver.library().is_known_module(source_str) {
                    resolver.stdlib_exports(source_str)
                } else {
                    resolver.module_exports(&src_abs, visiting)
                };
                let mut ns_sym = Symbol::new(SymbolKind::Namespace, *ns, 0);
                adopt_exports(out, &src_exports);
                let table = Arc::make_mut(&mut out.table);
                let name_atom = table.intern_name("*");
                let origin_atom = table.intern_name(src_abs.as_str());
                let ns_ty = table.intern(vn_core::TypeKind::Named(name_atom, Some(origin_atom)));
                ns_sym.ty = Some(Type::resolved(ns_ty));
                ns_sym.origin_module = Some(intern_origin(out, &src_abs));
                if let Some(kept) = out.get(ns_str) {
                    let kept_from = origin_text(bind, out, kept.origin_module, abs_path);
                    out.record_collision(ns_str.to_string(), kept_from, src_abs.clone());
                } else {
                    out.insert(ns_str.to_string(), ns_sym);
                }
            }
        }
    }
}

fn decl_export_names(decl: &Decl) -> Vec<Atom> {
    match decl {
        Decl::Variable(v) => v
            .declarators
            .iter()
            .filter_map(|d| match &d.id {
                Pattern::Identifier { name, .. } => Some(*name),
                Pattern::Array { .. }
                | Pattern::Object { .. }
                | Pattern::Assignment { .. }
                | Pattern::Rest { .. } => None,
            })
            .collect(),
        Decl::Function(f) => vec![f.id],
        Decl::Class(c) => c.id.into_iter().collect(),
        Decl::Enum(e) => vec![e.id],
        Decl::Interface(i) => vec![i.id],
        Decl::TypeAlias(t) => vec![t.id],
        Decl::Namespace(n) => vec![n.id],
        Decl::Import(_) | Decl::Export(_) | Decl::Extension(_) => Vec::new(),
    }
}

pub(super) fn lookup_global<'a>(bind: &'a BindResult, name: &str) -> Option<&'a Symbol> {
    let scope = bind.scopes.get(bind.global_scope);
    let atom = bind.interner.get(name)?;
    scope.bindings.get(&atom).map(|&id| bind.arena.get(id))
}
