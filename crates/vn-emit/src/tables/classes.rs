use super::signatures::{accessor_signature, intern_signature};
use super::NameIndex;
use crate::ty::{lower_type, NameResolver};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use vn_core::AtomInterner;
use vn_sem::bind::BindResult;
use vn_sem::types::{CheckerTyTable, ClassMemberKind};
use vn_tir::{Ancestry, BackendTy, ClassInfo, Signature, StaticInfo, TyTable, VtableEntry};
mod member;
use member::*;
mod statics;
pub(super) use statics::*;

type ForeignFields = std::collections::BTreeMap<Arc<str>, Vec<vn_sem::output::InheritedField>>;
pub(super) fn build_classes(
    bind: &BindResult,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &NameIndex,
    class_names: &[Arc<str>],
    foreign: &ForeignFields,
    foreign_parent_infos: &[ClassInfo],
) -> Vec<ClassInfo> {
    let mut built: Vec<Option<ClassInfo>> = vec![None; class_names.len()];
    for i in 0..class_names.len() {
        build_with_parents(
            bind,
            table,
            interner,
            tt,
            names,
            class_names,
            foreign,
            foreign_parent_infos,
            i,
            &mut built,
        );
    }
    built
        .into_iter()
        .map(|c| c.expect("every class is built"))
        .collect()
}
fn build_with_parents(
    bind: &BindResult,
    table: &CheckerTyTable,
    interner: &AtomInterner,
    tt: &mut TyTable,
    names: &NameIndex,
    class_names: &[Arc<str>],
    foreign: &ForeignFields,
    foreign_parent_infos: &[ClassInfo],
    i: usize,
    built: &mut [Option<ClassInfo>],
) {
    let mut chain = vec![i];
    let mut cur = i;
    while let Some(p) = bind
        .class_parents
        .get(&class_names[cur])
        .and_then(|p| names.parent_class_id(p))
        .map(|id| id.0 as usize)
    {
        if p >= class_names.len() || built[p].is_some() || chain.contains(&p) {
            break;
        }
        chain.push(p);
        cur = p;
    }
    for &c in chain.iter().rev() {
        if built[c].is_none() {
            tt.open_params(
                vn_tir::ParamOwner::Type(class_names[c].clone()),
                names.declared_params(&class_names[c]),
            );
            let info = build_one_class(
                bind,
                table,
                interner,
                tt,
                names,
                class_names,
                &class_names[c],
                foreign.get(&class_names[c]).map(Vec::as_slice),
                foreign_parent_infos,
                built,
            );
            tt.close_params();
            built[c] = Some(info);
        }
    }
}

pub(crate) fn inherited_constructor(
    classes: &[ClassInfo],
    class: vn_tir::ClassId,
) -> Option<vn_tir::SigId> {
    let mut current = Some(class);
    for _ in 0..=classes.len() {
        let info = classes.get(current?.0 as usize)?;
        if let Some(sig) = info.constructor {
            return Some(sig);
        }
        current = info.parent;
    }
    None
}
