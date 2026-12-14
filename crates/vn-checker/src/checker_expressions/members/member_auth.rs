use vn_sem::bind::BindResult;
use vn_sem::symbol::SymbolKind;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MemberAuth {
    pub pure: bool,
    pub kind: Option<SymbolKind>,
    pub deprecated: Option<String>,
    pub replaced_by: Option<String>,
    pub sid: Option<usize>,
}

impl MemberAuth {
    pub(crate) fn none() -> Self {
        Self::default()
    }

    pub(crate) fn of(bind: &BindResult, sid: Option<usize>) -> Self {
        let Some(sid) = sid else {
            return Self::none();
        };
        let Some(sym) = bind.arena.all().get(sid) else {
            return Self::none();
        };
        Self {
            pure: sym.is_pure,
            kind: Some(sym.kind),
            deprecated: sym.deprecated.clone(),
            replaced_by: sym.replaced_by.clone(),
            sid: Some(sid),
        }
    }

    pub(crate) fn of_symbol(sym: &vn_sem::symbol::Symbol, sid: Option<usize>) -> Self {
        Self {
            pure: sym.is_pure,
            kind: Some(sym.kind),
            deprecated: sym.deprecated.clone(),
            replaced_by: sym.replaced_by.clone(),
            sid,
        }
    }

    pub(crate) fn of_member(bind: &BindResult, m: &vn_sem::types::ClassMemberInfo) -> Self {
        match m.symbol_id {
            Some(sid) => match bind.arena.all().get(sid) {
                Some(sym) => Self::of_symbol(sym, Some(sid)),
                None => Self::of_info(m),
            },
            None => Self::of_info(m),
        }
    }

    pub(crate) fn of_info(info: &vn_sem::types::ClassMemberInfo) -> Self {
        Self {
            pure: info.is_pure,
            kind: info.symbol_kind,
            deprecated: None,
            replaced_by: None,
            sid: None,
        }
    }
}
