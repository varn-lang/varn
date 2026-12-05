use super::body::ModuleCtx;
use super::functions::{static_accessor_sig, static_method_sig};
use vn_sem::bind::BindResult;
use vn_tir::{SigId, TyTable};

pub(super) struct EnumScope<'a, 'm> {
    pub ctx: &'a ModuleCtx<'m>,
    pub bind: &'a BindResult,
    pub name: &'a str,
    pub enum_id: Option<vn_tir::EnumId>,
}

pub(super) fn enum_member_sig(
    ctx: &ModuleCtx<'_>,
    enum_id: Option<vn_tir::EnumId>,
    key: &str,
) -> SigId {
    enum_id
        .and_then(|id| ctx.enums.get(id.0 as usize))
        .and_then(|info| {
            let slot = info.member_slot(key)?;
            Some(info.member_at(slot)?.sig)
        })
        .unwrap_or_else(|| unreachable!("every instance member of an enum is in its vtable: {key}"))
}

pub(super) fn method_sig(
    scope: &EnumScope<'_, '_>,
    key: &str,
    is_static: bool,
    types: &mut TyTable,
) -> SigId {
    if !is_static {
        return enum_member_sig(scope.ctx, scope.enum_id, key);
    }
    scope
        .bind
        .type_members
        .enums
        .get(scope.name)
        .and_then(|members| static_method_sig(members, key, scope.ctx, types))
        .unwrap_or_else(|| unreachable!("the binder records every static method: {key}"))
}

pub(super) fn accessor_sig(
    scope: &EnumScope<'_, '_>,
    key: &str,
    accessor: vn_core::AccessorKind,
    is_static: bool,
    types: &mut TyTable,
) -> SigId {
    if !is_static {
        return enum_member_sig(scope.ctx, scope.enum_id, &accessor.key(key));
    }
    scope
        .bind
        .type_members
        .enums
        .get(scope.name)
        .and_then(|members| static_accessor_sig(members, key, accessor, scope.ctx, types))
        .unwrap_or_else(|| unreachable!("the binder records every static accessor: {key}"))
}
