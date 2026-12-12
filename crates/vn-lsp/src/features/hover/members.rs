use crate::document::DocumentState;
use vn_sem::semantic_info::{ResolvedMemberKind, ResolvedMemberSummary};
use vn_sem::types::DeclKind;

use super::card::member_kind_label;
use super::format::{format_summary_member, format_type_params_str};

const DYNAMIC: &str = vn_core::LangPrimitive::Dynamic.name();

pub struct MemberSig {
    pub kind: &'static str,
    pub owner: String,
    pub signature: String,
}

pub fn format_member_sig(
    state: &DocumentState,
    parent_name: &str,
    member: &ResolvedMemberSummary,
) -> MemberSig {
    let clean_parent = parent_name.trim().trim_end_matches(['.', ')', '(']);
    let has_parent =
        !clean_parent.is_empty() && clean_parent != DYNAMIC && clean_parent != member.name.as_ref();
    let name = &member.name;
    let owner = if has_parent {
        clean_parent.to_owned()
    } else {
        String::new()
    };
    let is_static = member.is_static && has_parent;
    let kind = member_kind_label(member.kind, is_static);

    let signature = match member.kind {
        ResolvedMemberKind::Property
        | ResolvedMemberKind::StaticProperty
        | ResolvedMemberKind::ExtensionProperty
        | ResolvedMemberKind::Getter => format!("{name}: {}", state.ty_text(&member.ty)),
        ResolvedMemberKind::Setter => {
            format!("set {name}({})", member_params(state, member))
        }
        ResolvedMemberKind::Constructor => {
            let class = if has_parent {
                format!(" {clean_parent}")
            } else {
                String::new()
            };
            format!("constructor{class}({})", member_params(state, member))
        }
        ResolvedMemberKind::Method
        | ResolvedMemberKind::StaticMethod
        | ResolvedMemberKind::ExtensionMethod => {
            let params = member_params(state, member);
            let ret = member_return(state, member);
            format!("function {name}({params}): {ret}")
        }
        ResolvedMemberKind::NestedType(k @ (DeclKind::Class | DeclKind::Interface)) => {
            let tp = format_type_params_str(state, &member.ty);
            format_nested(state, k.label(), "", member, &tp)
        }
        ResolvedMemberKind::NestedType(k @ DeclKind::Namespace) => {
            format_nested(state, k.label(), "", member, "")
        }
        ResolvedMemberKind::NestedType(k @ DeclKind::Enum) => {
            format!("{} {name}", k.label())
        }
        ResolvedMemberKind::EnumMember => format_enum_member(name, ""),
    };
    MemberSig {
        kind,
        owner,
        signature,
    }
}

pub fn format_enum_member(member_name: &str, init_value: &str) -> String {
    if init_value.is_empty() {
        member_name.to_owned()
    } else {
        format!("{member_name} = {init_value}")
    }
}

fn format_nested(
    state: &DocumentState,
    keyword: &str,
    owner: &str,
    m: &ResolvedMemberSummary,
    type_params: &str,
) -> String {
    let head = format!("{keyword} {owner}{}{type_params}", m.name);
    let inner_members = state.members_of_type(&state.db.named_type(&m.name));
    if inner_members.is_empty() {
        return head;
    }
    let mut lines = vec![format!("{head} {{")];
    for inner in &inner_members {
        lines.push(format_summary_member(state, inner));
    }
    lines.push("}".to_owned());
    lines.join("\n")
}

fn member_params(state: &DocumentState, m: &ResolvedMemberSummary) -> String {
    let Some(ft) = state.db.fn_shape(&m.ty) else {
        return String::new();
    };
    ft.params
        .iter()
        .map(|p| {
            format!(
                "{}: {}",
                p.name.as_deref().unwrap_or("arg"),
                state.db.id_text(p.ty)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn member_return(state: &DocumentState, m: &ResolvedMemberSummary) -> String {
    match state.db.fn_shape(&m.ty) {
        Some(ft) => state.db.id_text(ft.return_type),
        None => state.ty_text(&m.ty),
    }
}
