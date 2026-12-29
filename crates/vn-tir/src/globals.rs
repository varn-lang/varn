use crate::module::{TirClassDef, TirModule};
use crate::walk::visit_stmts;
use crate::{Resolution, TirExpr, TirExprKind, TirStmt};
use rustc_hash::{FxHashMap, FxHashSet};

pub(crate) fn assigned_global(e: &TirExpr) -> Option<u32> {
    if let TirExprKind::Assign { target, .. } = &e.kind
        && let Resolution::GlobalSlot(slot) = target.res
    {
        return Some(slot);
    }
    None
}

pub fn rebound_globals(module: &TirModule) -> FxHashSet<u32> {
    let mut rebound = FxHashSet::default();
    for function in &module.functions {
        visit_stmts(&function.body, &mut |e| rebound.extend(assigned_global(e)));
    }
    let built_at_top: FxHashSet<u32> = module
        .top_level
        .body
        .iter()
        .filter_map(|stmt| match stmt {
            TirStmt::BuildClass(ordinal) => Some(*ordinal),
            TirStmt::Expr(_)
            | TirStmt::Let { .. }
            | TirStmt::Return(_)
            | TirStmt::If { .. }
            | TirStmt::Loop { .. }
            | TirStmt::Break
            | TirStmt::Continue
            | TirStmt::NoMatch(_)
            | TirStmt::Throw(_)
            | TirStmt::Try { .. } => None,
        })
        .collect();
    for (ordinal, def) in module.class_defs.iter().enumerate() {
        if !built_at_top.contains(&(ordinal as u32)) {
            rebound.extend(class_slots(module, def));
        }
    }
    rebound
}

fn class_slots(module: &TirModule, def: &TirClassDef) -> Vec<u32> {
    let variants = def
        .enum_id
        .into_iter()
        .flat_map(|id| def.variants.iter().map(move |v| (id, v)))
        .map(|(id, variant)| crate::variant_global(id, &variant.name));
    std::iter::once(def.name.clone())
        .chain(variants)
        .filter_map(|name| module.global_names.iter().position(|n| *n == name))
        .map(|slot| slot as u32)
        .collect()
}

pub fn unit_variants(module: &TirModule) -> FxHashMap<u32, i64> {
    let slots: FxHashMap<&str, u32> = (module.global_names.iter())
        .map(|name| name.as_ref())
        .zip(0u32..)
        .collect();
    let mut units = FxHashMap::default();
    for (id, info) in (0u32..).zip(&module.enums) {
        for variant in info.variants.iter().filter(|v| v.payload.is_empty()) {
            let global = crate::variant_global(crate::EnumId(id), &variant.name);
            if let Some(&slot) = slots.get(global.as_ref()) {
                units.insert(slot, variant.tag);
            }
        }
    }
    units
}
