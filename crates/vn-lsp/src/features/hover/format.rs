use crate::document::{Declared, DocumentState, SymbolView};
use std::sync::Arc;
use vn_core::ast::EnumField;
use vn_core::TokenKind;
use vn_sem::semantic_info::{ResolvedMemberKind, ResolvedMemberSummary};
use vn_sem::symbol::SymbolKind;
use vn_sem::types::{DeclKind, Type};

pub fn format_type_params(type_params: &[String]) -> String {
    if type_params.is_empty() {
        String::new()
    } else {
        format!("<{}>", type_params.join(", "))
    }
}

pub fn format_type_params_str(state: &DocumentState, ty: &vn_sem::types::Type) -> String {
    match state.db.ty_kind(ty) {
        vn_core::TypeKind::Generic(_, args, _) => {
            let names: Vec<String> = state
                .db
                .ty_list(args)
                .iter()
                .map(|a| state.ty_text(a))
                .collect();
            format!("<{}>", names.join(", "))
        }
        vn_core::TypeKind::Primitive(_)
        | vn_core::TypeKind::Unique(..)
        | vn_core::TypeKind::Literal(_)
        | vn_core::TypeKind::This
        | vn_core::TypeKind::Array(_)
        | vn_core::TypeKind::Union(_)
        | vn_core::TypeKind::Tuple(_)
        | vn_core::TypeKind::Named(_, _)
        | vn_core::TypeKind::Fn(_)
        | vn_core::TypeKind::Record(_)
        | vn_core::TypeKind::Interface(_)
        | vn_core::TypeKind::EnumVariant { .. }
        | vn_core::TypeKind::TypePredicate { .. } => String::new(),
    }
}

fn format_alias(state: &DocumentState, sym: SymbolView<'_>) -> String {
    let params = sym.type_params();
    if !params.is_empty() {
        let head = format!("type {}{}", sym.name(), format_type_params(&params));
        return match state.alias_body(sym) {
            Some(body) => format!("{head} = {}", state.ty_text(&body)),
            None => head,
        };
    }
    match state.db.ty_kind(sym.ty()) {
        vn_core::TypeKind::Unique(_, _, base) => {
            format!("type {} = unique {}", sym.name(), base.name())
        }
        vn_core::TypeKind::Primitive(_)
        | vn_core::TypeKind::Literal(_)
        | vn_core::TypeKind::This
        | vn_core::TypeKind::Array(_)
        | vn_core::TypeKind::Union(_)
        | vn_core::TypeKind::Tuple(_)
        | vn_core::TypeKind::Named(..)
        | vn_core::TypeKind::Generic(..)
        | vn_core::TypeKind::Fn(_)
        | vn_core::TypeKind::Record(_)
        | vn_core::TypeKind::Interface(_)
        | vn_core::TypeKind::EnumVariant { .. }
        | vn_core::TypeKind::TypePredicate { .. } => {
            format!("type {} = {}", sym.name(), sym.type_str())
        }
    }
}

pub fn format_signature(state: &DocumentState, sym: SymbolView<'_>) -> String {
    match sym.kind() {
        SymbolKind::Function | SymbolKind::Method => format_fn(sym),
        SymbolKind::Class => format_class(state, sym),
        SymbolKind::Interface => format_interface(state, sym),
        SymbolKind::TypeAlias => format_alias(state, sym),
        SymbolKind::Enum => format_enum(state, sym),
        SymbolKind::Namespace => format_namespace(state, sym),
        SymbolKind::Const => format_binding("const", sym),
        SymbolKind::Let => format_binding("let", sym),
        SymbolKind::Var => format_binding("var", sym),
        SymbolKind::Parameter => format_param(sym),
        SymbolKind::Property => format_binding("let", sym),
        SymbolKind::Extension => {
            if sym.type_str().is_empty() {
                format!("extension {}", sym.name())
            } else {
                format!("extension {} on {}", sym.name(), sym.type_str())
            }
        }
        SymbolKind::TypeParameter => format!("type {}", sym.name()),
        SymbolKind::EnumMember => sym.name().to_owned(),
    }
}

fn format_fn(sym: SymbolView<'_>) -> String {
    let async_prefix = if sym.is_async() { "async " } else { "" };
    let kw = if sym.kind() == SymbolKind::Method {
        ""
    } else {
        "function "
    };
    let tp = format_type_params(&sym.type_params());
    let gen_star = if sym.is_generator() { "*" } else { "" };
    if sym.is_arrow() {
        return format!(
            "{}{}{} {}{}: {}",
            async_prefix,
            kw,
            gen_star,
            sym.name(),
            tp,
            sym.type_str()
        );
    }
    format!(
        "{}{}{}{}{}({}): {}",
        async_prefix,
        kw,
        gen_star,
        sym.name(),
        tp,
        sym.params_str(),
        sym.type_str()
    )
}

fn format_param(sym: SymbolView<'_>) -> String {
    if sym.type_str().is_empty() {
        format!("let {}", sym.name())
    } else {
        format!("let {}: {}", sym.name(), sym.type_str())
    }
}

pub fn format_variant(
    state: &DocumentState,
    variant: &Declared,
    payload: &[(Arc<str>, Type)],
) -> String {
    format!(
        "{}.{}",
        owner_name(variant),
        variant_body(state, variant, payload)
    )
}

pub fn owner_name(variant: &Declared) -> &str {
    variant
        .scope()
        .and_then(|scope| scope.rsplit(TokenKind::ColonColon.as_str()).next())
        .unwrap_or_default()
}

fn variant_body(state: &DocumentState, variant: &Declared, payload: &[(Arc<str>, Type)]) -> String {
    let name = variant.view(state).name();
    if !payload.is_empty() {
        let mut positional = 0;
        let fields: Vec<String> = payload
            .iter()
            .map(|(field, ty)| {
                let ty = state.ty_text(ty);
                if **field == *EnumField::positional_name(positional) {
                    positional += 1;
                    ty
                } else {
                    format!("{field}: {ty}")
                }
            })
            .collect();
        return format!("{name}({})", fields.join(", "));
    }
    match variant.written_tag(state) {
        Some(tag) => format!("{name} = {tag}"),
        None => name.to_owned(),
    }
}

fn format_enum(state: &DocumentState, sym: SymbolView<'_>) -> String {
    let head = format!(
        "enum {}{}",
        sym.name(),
        format_type_params(&sym.type_params())
    );
    let variants: Vec<String> = state
        .members_declared_in(sym.ty())
        .iter()
        .filter_map(|variant| Some(variant_body(state, variant, &variant.payload(state)?)))
        .collect();
    block(head, &variants, ",")
}

fn block(head: String, lines: &[String], end: &str) -> String {
    if lines.is_empty() {
        return head;
    }
    let body: String = lines
        .iter()
        .map(|line| format!("  {line}{end}\n"))
        .collect();
    format!("{head} {{\n{body}}}")
}

fn nested_line(state: &DocumentState, sym: SymbolView<'_>) -> String {
    let params = format_type_params(&sym.type_params());
    let keyword = match sym.kind() {
        SymbolKind::Class => class_keyword(state, sym),
        SymbolKind::Interface => DeclKind::Interface.label(),
        SymbolKind::Enum => DeclKind::Enum.label(),
        SymbolKind::Namespace => DeclKind::Namespace.label(),
        SymbolKind::TypeAlias
        | SymbolKind::Var
        | SymbolKind::Let
        | SymbolKind::Const
        | SymbolKind::Function
        | SymbolKind::Parameter
        | SymbolKind::Property
        | SymbolKind::Method
        | SymbolKind::TypeParameter
        | SymbolKind::Extension
        | SymbolKind::EnumMember => return format_signature(state, sym),
    };
    format!("{keyword} {}{params}", sym.name())
}

fn is_primitive_class_name(name: &str) -> bool {
    vn_core::LangPrimitive::of(name).is_some()
}

fn class_keyword(state: &DocumentState, sym: SymbolView<'_>) -> &'static str {
    if state.is_struct(sym) {
        vn_core::TokenKind::Struct.as_str()
    } else {
        DeclKind::Class.label()
    }
}

fn format_class(state: &DocumentState, sym: SymbolView<'_>) -> String {
    let keyword = class_keyword(state, sym);
    let tp = format_type_params(&sym.type_params());
    let members = state.members_of(sym);
    if members.is_empty() || is_primitive_class_name(sym.name()) {
        return format!("{keyword} {}{}", sym.name(), tp);
    }
    let mut lines = vec![format!("{keyword} {}{} {{", sym.name(), tp)];
    for m in &members {
        lines.push(format_summary_member(state, m));
    }
    lines.push("}".to_owned());
    lines.join("\n")
}

fn format_interface(state: &DocumentState, sym: SymbolView<'_>) -> String {
    let tp = format_type_params(&sym.type_params());
    let members = state.members_of(sym);
    if members.is_empty() {
        return format!("interface {}{}", sym.name(), tp);
    }
    let mut lines = vec![format!("interface {}{} {{", sym.name(), tp)];
    for m in &members {
        lines.push(format_summary_member(state, m));
    }
    lines.push("}".to_owned());
    lines.join("\n")
}

fn format_namespace(state: &DocumentState, sym: SymbolView<'_>) -> String {
    let members: Vec<String> = state
        .members_declared_in(sym.ty())
        .iter()
        .map(|member| nested_line(state, member.view(state)))
        .collect();
    block(format!("namespace {}", sym.name()), &members, "")
}

fn format_binding(keyword: &str, sym: SymbolView<'_>) -> String {
    if sym.type_str().is_empty() {
        format!("{} {}", keyword, sym.name())
    } else {
        format!("{} {}: {}", keyword, sym.name(), sym.type_str())
    }
}

pub fn format_summary_member(state: &DocumentState, m: &ResolvedMemberSummary) -> String {
    let indent = "  ";
    let static_prefix = if m.is_static { "static " } else { "" };
    let optional = if m.optional { "?" } else { "" };

    let shape = state.db.fn_shape(&m.ty);
    match shape {
        Some(ft) if !matches!(m.kind, ResolvedMemberKind::Getter) => {
            let params = ft
                .params
                .iter()
                .map(|p| {
                    format!(
                        "{}{}{}: {}",
                        if p.is_rest { "..." } else { "" },
                        p.name.as_deref().unwrap_or("arg"),
                        if p.optional { "?" } else { "" },
                        state.db.id_text(p.ty),
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{indent}{static_prefix}{}{optional}({params}): {}",
                m.name,
                state.db.id_text(ft.return_type)
            )
        }
        None | Some(_) => match m.kind {
            ResolvedMemberKind::Getter => {
                let ty = state.ty_text(&m.ty);
                format!("{indent}{static_prefix}get {}(): {ty}", m.name)
            }
            ResolvedMemberKind::Setter => {
                let ty = state.ty_text(&m.ty);
                format!("{indent}{static_prefix}set {}({ty})", m.name)
            }
            ResolvedMemberKind::EnumMember => format!("{indent}{}", m.name),
            ResolvedMemberKind::Method
            | ResolvedMemberKind::Property
            | ResolvedMemberKind::StaticMethod
            | ResolvedMemberKind::StaticProperty
            | ResolvedMemberKind::ExtensionMethod
            | ResolvedMemberKind::ExtensionProperty
            | ResolvedMemberKind::NestedType(_)
            | ResolvedMemberKind::Constructor => format!(
                "{indent}{static_prefix}{}{optional}: {}",
                m.name,
                state.ty_text(&m.ty)
            ),
        },
    }
}
