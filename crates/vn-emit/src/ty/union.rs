use super::lower::{lower_type, NEVER_TY};
use super::resolve::NameResolver;
use vn_core::{AtomInterner, TypeKind};
use vn_sem::types::{CheckerTyTable, Type};
use vn_tir::{BackendTy, DynReason, TyTable};

pub(super) fn lower_union(
    members: vn_sem::types::TyListId,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &dyn NameResolver,
) -> BackendTy {
    let member_ids = names
        .reduced_union(members)
        .unwrap_or_else(|| table.get_list(members));
    let is_null = |id: &vn_sem::types::CheckerTyId| {
        matches!(
            table.get(*id),
            TypeKind::Primitive(vn_core::LangPrimitive::Null)
        )
    };
    let non_null: Vec<&vn_sem::types::CheckerTyId> =
        member_ids.iter().filter(|id| !is_null(id)).collect();

    fn common_base(
        non_null: &[&vn_sem::types::CheckerTyId],
        table: &CheckerTyTable,
        interner: &AtomInterner,
        tt: &mut TyTable,
        names: &dyn NameResolver,
    ) -> Option<BackendTy> {
        let mut iter = non_null
            .iter()
            .map(|id| lower_type(&Type::resolved(**id), table, interner, tt, names));
        let first = iter.next()?;
        if matches!(first, BackendTy::Dynamic(_)) {
            return None;
        }
        let rest: Vec<BackendTy> = iter.collect();
        if rest.iter().all(|t| *t == first) {
            return Some(first);
        }
        let base = first.representation();
        let distinct = |t: &BackendTy| t.remembers_its_type();
        if distinct(&first) || rest.iter().any(distinct) {
            return None;
        }
        rest.iter()
            .all(|t| t.representation() == base)
            .then_some(base)
    }

    let reserved = tt.take_pending_union();
    let sum = |tt: &mut TyTable| {
        let members: Vec<BackendTy> = member_ids
            .iter()
            .map(|id| lower_type(&Type::resolved(*id), table, interner, tt, names))
            .collect();
        let id = match reserved {
            Some(id) => {
                tt.fill_union(id, members);
                id
            }
            None => tt.intern_union(members),
        };
        BackendTy::Dynamic(DynReason::Union(id))
    };
    let narrowed = match non_null.as_slice() {
        [] if non_null.len() != member_ids.len() => Some(BackendTy::Nullable(NEVER_TY)),
        [only] if non_null.len() == member_ids.len() => Some(lower_type(
            &Type::resolved(**only),
            table,
            interner,
            tt,
            names,
        )),
        [only] => {
            let inner = lower_type(&Type::resolved(**only), table, interner, tt, names);
            Some(BackendTy::Nullable(tt.intern(inner)))
        }
        _ => common_base(&non_null, table, interner, tt, names).map(|base| {
            if non_null.len() == member_ids.len() {
                base
            } else {
                BackendTy::Nullable(tt.intern(base))
            }
        }),
    };
    match (narrowed, reserved) {
        (Some(ty), Some(id)) if !tt.is_referenced(id) => {
            tt.discard_union(id);
            ty
        }
        (Some(ty), None) => ty,
        (Some(_) | None, Some(_) | None) => sum(tt),
    }
}
