use super::receiver_pattern::{ExtensionCandidate, NameOf, ReceiverPattern};
use crate::types::Type;
use rustc_hash::FxHashMap;
use std::sync::Arc;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Extensions {
    #[serde(serialize_with = "crate::portable::canonical::sorted_nested")]
    pub methods: FxHashMap<Arc<str>, FxHashMap<Arc<str>, Vec<ExtensionCandidate>>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted_nested")]
    pub getters: FxHashMap<Arc<str>, FxHashMap<Arc<str>, Vec<ExtensionCandidate>>>,
    #[serde(serialize_with = "crate::portable::canonical::sorted_nested")]
    pub setters: FxHashMap<Arc<str>, FxHashMap<Arc<str>, Vec<ExtensionCandidate>>>,
    #[serde(default)]
    pub forwarded: std::collections::BTreeSet<Arc<str>>,
}

type ExtensionBuckets = FxHashMap<Arc<str>, FxHashMap<Arc<str>, Vec<ExtensionCandidate>>>;

impl Extensions {
    fn table(&self, kind: vn_core::extension_names::ExtensionKind) -> &ExtensionBuckets {
        use vn_core::extension_names::ExtensionKind;
        match kind {
            ExtensionKind::Method => &self.methods,
            ExtensionKind::Getter => &self.getters,
            ExtensionKind::Setter => &self.setters,
        }
    }

    fn table_mut(
        &mut self,
        kind: vn_core::extension_names::ExtensionKind,
    ) -> &mut ExtensionBuckets {
        use vn_core::extension_names::ExtensionKind;
        match kind {
            ExtensionKind::Method => &mut self.methods,
            ExtensionKind::Getter => &mut self.getters,
            ExtensionKind::Setter => &mut self.setters,
        }
    }

    pub fn absorb(&mut self, other: &Extensions) {
        use vn_core::extension_names::ExtensionKind;
        self.forwarded.extend(other.forwarded.iter().cloned());
        for kind in ExtensionKind::ALL {
            for (head, members) in other.table(kind) {
                for (member, candidates) in members {
                    for candidate in candidates {
                        let _ = self.record(kind, head, member, candidate.clone());
                    }
                }
            }
        }
    }

    pub fn record(
        &mut self,
        kind: vn_core::extension_names::ExtensionKind,
        head: &str,
        member: &str,
        candidate: ExtensionCandidate,
    ) -> Result<(), Arc<str>> {
        let slot = self
            .table_mut(kind)
            .entry(Arc::from(head))
            .or_default()
            .entry(Arc::from(member))
            .or_default();
        if slot.iter().any(|c| c.mangled == candidate.mangled) {
            return Ok(());
        }
        let rank = candidate.pattern.specificity();
        if let Some(clash) = slot
            .iter()
            .find(|c| c.pattern.specificity() == rank && c.pattern.overlaps(&candidate.pattern))
        {
            return Err(clash.mangled.clone());
        }
        slot.push(candidate);
        slot.sort_by(|a, b| a.mangled.cmp(&b.mangled));
        Ok(())
    }

    pub fn matching(
        &self,
        kind: vn_core::extension_names::ExtensionKind,
        receiver: Type,
        member: &str,
        table: &crate::types::CheckerTyTable,
        name_of: NameOf,
    ) -> Vec<Arc<str>> {
        let Some(concrete) = ReceiverPattern::of(receiver, table, name_of, &[]) else {
            return Vec::new();
        };
        concrete
            .head()
            .and_then(|head| self.table(kind).get(&head))
            .and_then(|bucket| bucket.get(member))
            .map(|candidates| by_specificity(candidates, &concrete))
            .unwrap_or_default()
    }

    pub fn candidates_named(
        &self,
        kind: vn_core::extension_names::ExtensionKind,
        receiver: Type,
        member: &str,
        table: &crate::types::CheckerTyTable,
        name_of: NameOf,
    ) -> Vec<Arc<str>> {
        ReceiverPattern::of(receiver, table, name_of, &[])
            .and_then(|concrete| concrete.head())
            .and_then(|head| self.table(kind).get(&head))
            .and_then(|bucket| bucket.get(member))
            .map(|candidates| candidates.iter().map(|c| c.mangled.clone()).collect())
            .unwrap_or_default()
    }

    pub fn matching_members(
        &self,
        kind: vn_core::extension_names::ExtensionKind,
        receiver: Type,
        table: &crate::types::CheckerTyTable,
        name_of: NameOf,
    ) -> Vec<(Arc<str>, Vec<Arc<str>>)> {
        let Some(concrete) = ReceiverPattern::of(receiver, table, name_of, &[]) else {
            return Vec::new();
        };
        let Some(bucket) = concrete.head().and_then(|head| self.table(kind).get(&head)) else {
            return Vec::new();
        };
        let mut out: Vec<(Arc<str>, Vec<Arc<str>>)> = bucket
            .iter()
            .map(|(member, candidates)| (member.clone(), by_specificity(candidates, &concrete)))
            .filter(|(_, found)| !found.is_empty())
            .collect();
        out.sort();
        out
    }

    pub fn all_mangled(&self) -> Vec<Arc<str>> {
        use vn_core::extension_names::ExtensionKind;
        let mut out: Vec<Arc<str>> = ExtensionKind::ALL
            .into_iter()
            .flat_map(|kind| self.table(kind).values())
            .flat_map(|members| members.values())
            .flatten()
            .map(|c| c.mangled.clone())
            .collect();
        out.sort();
        out.dedup();
        out
    }
}

fn by_specificity(candidates: &[ExtensionCandidate], concrete: &ReceiverPattern) -> Vec<Arc<str>> {
    let mut found: Vec<&ExtensionCandidate> = candidates
        .iter()
        .filter(|c| c.pattern.matches(concrete, &mut Vec::new()))
        .collect();
    found.sort_by(|a, b| {
        b.pattern
            .specificity()
            .cmp(&a.pattern.specificity())
            .then_with(|| a.mangled.cmp(&b.mangled))
    });
    found.into_iter().map(|c| c.mangled.clone()).collect()
}
