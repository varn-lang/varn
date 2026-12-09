use std::collections::BTreeMap;
use std::path::Path;
use vn_core::ImportSpecifier;
use vn_sem::resolver::ImportResolver;

use super::facts::{read, Binding, Facts, Target, Use};

#[derive(Default)]
pub(super) struct ModuleAuthority {
    declarations: BTreeMap<String, u64>,
    exports: BTreeMap<String, u64>,
    pub load: u64,
}

impl ModuleAuthority {
    pub fn of(&self, member: Option<&str>) -> u64 {
        match member {
            Some(name) => self.exports.get(name).copied().unwrap_or(0),
            None => self.exports.values().fold(0, |all, mask| all | mask),
        }
    }
}

struct Loaded {
    facts: Facts,
    targets: BTreeMap<String, String>,
}

pub(super) struct Derivation<'a> {
    session: &'a crate::ModuleResolver,
    modules: BTreeMap<String, Loaded>,
    solved: BTreeMap<String, ModuleAuthority>,
    empty: ModuleAuthority,
}

impl<'a> Derivation<'a> {
    pub fn new(session: &'a crate::ModuleResolver) -> Self {
        Self {
            session,
            modules: BTreeMap::new(),
            solved: BTreeMap::new(),
            empty: ModuleAuthority::default(),
        }
    }

    pub fn imported(
        &mut self,
        from: &str,
        specifier: &str,
    ) -> Result<&ModuleAuthority, crate::PipelineError> {
        let Some(id) = self.resolve(from, specifier)? else {
            return Ok(&self.empty);
        };
        if !self.modules.contains_key(&id) {
            self.load(id.clone())?;
            self.solve();
        }
        Ok(self.solved.get(&id).unwrap_or(&self.empty))
    }

    fn resolve(&self, from: &str, specifier: &str) -> Result<Option<String>, crate::PipelineError> {
        match ImportSpecifier::parse(specifier) {
            ImportSpecifier::Stdlib(_) | ImportSpecifier::Core(_) | ImportSpecifier::Runtime(_) => {
                Ok(Some(specifier.to_string()))
            }
            ImportSpecifier::Relative(_) | ImportSpecifier::Package(_) => {
                let dir = Path::new(from).parent().unwrap_or_else(|| Path::new("."));
                Ok(crate::module_precompile::resolve_import_specifier(
                    self.session.library(),
                    specifier,
                    dir,
                )?)
            }
        }
    }

    fn load(&mut self, first: String) -> Result<(), crate::PipelineError> {
        let mut pending = vec![first];
        while let Some(id) = pending.pop() {
            if self.modules.contains_key(&id) {
                continue;
            }
            let source = match self.session.library().module(&id) {
                Some(provided) => provided.source.to_string(),
                None => self
                    .session
                    .read_text(&id)
                    .map_err(|e| format!("cannot read module '{id}': {e}"))?
                    .to_string(),
            };
            let (program, arena, interner) =
                crate::stages::quiet_parse::parse_module(&source, &id)?;
            let facts = read(&program, &arena, &interner);
            let mut targets = BTreeMap::new();
            for specifier in specifiers(&facts) {
                if let Some(target) = self.resolve(&id, specifier)? {
                    pending.push(target.clone());
                    targets.insert(specifier.to_string(), target);
                }
            }
            self.modules.insert(id, Loaded { facts, targets });
        }
        Ok(())
    }

    fn solve(&mut self) {
        loop {
            let mut changed = false;
            for (id, module) in &self.modules {
                let next = self.step(id, module);
                let current = self.solved.entry(id.clone()).or_default();
                changed |= current.load != next.load
                    || current.declarations != next.declarations
                    || current.exports != next.exports;
                *current = next;
            }
            if !changed {
                break;
            }
        }
    }

    fn step(&self, id: &str, module: &Loaded) -> ModuleAuthority {
        let own = self.solved.get(id).unwrap_or(&self.empty);
        let target = |specifier: &str| {
            module
                .targets
                .get(specifier)
                .and_then(|target| self.solved.get(target))
                .unwrap_or(&self.empty)
        };
        let reached = |used: &Use| match &used.target {
            Target::Local(local) => own.declarations.get(local).copied().unwrap_or(0),
            Target::Imported(Binding { source, member }) => target(source).of(member.as_deref()),
        };
        let facts = &module.facts;
        let mut next = ModuleAuthority::default();
        for (name, declared) in &facts.declarations {
            let mask = declared
                .uses
                .iter()
                .fold(declared.mask, |m, u| m | reached(u));
            next.declarations.insert(name.clone(), mask);
        }
        next.load = facts
            .load
            .uses
            .iter()
            .fold(facts.load.mask, |m, u| m | reached(u));
        for (specifier, _) in &facts.dependencies {
            next.load |= target(specifier).load;
        }
        for (specifier, _) in &facts.forwarded {
            next.exports.extend(target(specifier).exports.clone());
        }
        for (name, used) in &facts.exported {
            next.exports.insert(name.clone(), reached(used));
        }
        next
    }
}

fn specifiers(facts: &Facts) -> impl Iterator<Item = &str> {
    let declared = facts.declarations.values().flat_map(|d| &d.uses);
    let used = declared
        .chain(&facts.load.uses)
        .chain(facts.exported.values())
        .filter_map(|used| match &used.target {
            Target::Imported(binding) => Some(binding.source.as_str()),
            Target::Local(_) => None,
        });
    facts
        .dependencies
        .iter()
        .chain(&facts.forwarded)
        .map(|(specifier, _)| specifier.as_str())
        .chain(used)
}
