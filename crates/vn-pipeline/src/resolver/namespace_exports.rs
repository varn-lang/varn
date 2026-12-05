use std::sync::Arc;
use vn_sem::bind::BindResult;
use vn_sem::exports::ExportMap;
use vn_sem::symbol::{Symbol, SymbolKind};
use vn_sem::types::DeclKind;
use vn_sem::types::{ClassMemberInfo, ClassMemberKind};

pub(super) fn export_declared(
    bind: &BindResult,
    declared: &str,
    exported: &str,
    abs_path: &str,
    out: &mut ExportMap,
) {
    let Some(listed) = bind.members_local(vn_sem::types::DeclKind::Namespace, declared) else {
        return;
    };
    let mut paths = Vec::new();
    value_paths(listed, "", &mut paths);
    for (path, member) in paths {
        let table = Arc::make_mut(&mut out.table);
        let key = format!("{exported}::{path}");
        let mut sym = Symbol::new(SymbolKind::Const, table.intern_name(&key), member.line);
        sym.ty = Some(member.ty);
        sym.origin_module = Some(table.intern_name(abs_path));
        sym.original_name = Some(table.intern_name(&key));
        sym.forward = member
            .symbol_id
            .and_then(|id| bind.arena.get(id).forward.clone());
        out.insert(key, sym);
    }
}

pub(super) fn forward(src: &ExportMap, local: &str, exported: &str, out: &mut ExportMap) {
    let prefix = format!("{local}::");
    let mut keys: Vec<&String> = src.keys().filter(|k| k.starts_with(&prefix)).collect();
    keys.sort();
    for key in keys {
        let Some(sym) = src.get(key) else {
            continue;
        };
        out.insert(format!("{exported}::{}", &key[prefix.len()..]), sym.clone());
    }
}

pub(super) fn carry_imported(
    bind: &BindResult,
    binding: &Symbol,
    root: &str,
    members: &[vn_sem::bind::NamespaceMember],
    exported: &str,
    out: &mut ExportMap,
) {
    let Some(origin) = binding
        .origin_module
        .and_then(|a| bind.interner.try_resolve(a).map(str::to_owned))
    else {
        return;
    };
    for member in members {
        let table = Arc::make_mut(&mut out.table);
        let key = format!("{exported}::{}", member.name);
        let mut sym = Symbol::new(SymbolKind::Const, table.intern_name(&key), 0);
        sym.ty = member.ty;
        sym.origin_module = Some(table.intern_name(&origin));
        sym.original_name = Some(table.intern_name(&format!("{root}::{}", member.name)));
        out.insert(key, sym);
    }
}

fn value_paths<'a>(
    listed: &'a [ClassMemberInfo],
    outer: &str,
    out: &mut Vec<(String, &'a ClassMemberInfo)>,
) {
    for member in listed {
        let path = if outer.is_empty() {
            member.name.to_string()
        } else {
            format!("{outer}::{}", member.name)
        };
        match member.kind {
            ClassMemberKind::Function
            | ClassMemberKind::Variable
            | ClassMemberKind::Type(DeclKind::Class)
            | ClassMemberKind::Type(DeclKind::Enum) => out.push((path, member)),
            ClassMemberKind::Type(DeclKind::Namespace) => value_paths(&member.members, &path, out),
            ClassMemberKind::Constructor
            | ClassMemberKind::Method
            | ClassMemberKind::Property
            | ClassMemberKind::Getter
            | ClassMemberKind::Setter
            | ClassMemberKind::Type(DeclKind::Interface) => {}
        }
    }
}
