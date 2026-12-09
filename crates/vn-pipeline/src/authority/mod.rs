mod derive;
mod facts;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use vn_core::ast::{AstArena, Program};
use vn_core::sandbox::Capability;
use vn_core::source::SourceRange;
use vn_core::{AtomInterner, Diagnostic, DiagnosticBag, ErrorCode, ImportSpecifier};
use vn_modules::project::{package_owner, Manifest, PackageOwner, MANIFEST_FILE};

use derive::Derivation;
use facts::Target;

pub(crate) struct Module<'a> {
    pub path: &'a str,
    pub source: &'a str,
    pub program: &'a Program,
    pub arena: &'a AstArena,
    pub interner: &'a AtomInterner,
}

pub(crate) fn grants_of(project_root: &Path) -> Result<BTreeMap<String, u64>, String> {
    let Some(manifest) = Manifest::load_in(project_root).map_err(|e| e.to_string())? else {
        return Ok(BTreeMap::new());
    };
    manifest
        .permissions
        .iter()
        .map(|(package, domains)| {
            let mut mask = 0;
            for domain in domains {
                let capability = Capability::of(domain).ok_or_else(|| {
                    format!("unknown permission `{domain}` for '{package}' in vn.toml")
                })?;
                mask |= capability.bit();
            }
            Ok((package.clone(), mask))
        })
        .collect()
}

pub(crate) fn enforce(
    session: &crate::ModuleResolver,
    modules: &[Module],
) -> Result<Vec<(String, u64)>, crate::PipelineError> {
    let mut derivation = Derivation::new(session);
    let mut granted: BTreeMap<PathBuf, BTreeMap<String, u64>> = BTreeMap::new();
    for module in modules {
        let Some(owner) = package_owner(module.path) else {
            continue;
        };
        if !granted.contains_key(&owner.project_root) {
            granted.insert(owner.project_root.clone(), grants_of(&owner.project_root)?);
        }
        let allowed = granted[&owner.project_root]
            .get(&owner.name)
            .copied()
            .unwrap_or(0);
        let found = review(&mut derivation, module, &owner, allowed)?;
        if !found.is_empty() {
            let mut bag = DiagnosticBag::new();
            for diagnostic in found {
                bag.push(diagnostic.with_file(vn_core::paths::relative_to_cwd(module.path)));
            }
            return Err(crate::PipelineError::diagnostics(
                module.path,
                module.source,
                bag,
            ));
        }
    }
    Ok(granted
        .keys()
        .filter_map(|root| manifest_stamp(root))
        .collect())
}

fn manifest_stamp(project_root: &Path) -> Option<(String, u64)> {
    let path = project_root.join(MANIFEST_FILE);
    let text = std::fs::read(&path).ok()?;
    Some((
        vn_core::paths::portable_path(&path.to_string_lossy()),
        vn_core::fingerprint::fingerprint(&text),
    ))
}

fn review(
    derivation: &mut Derivation,
    module: &Module,
    owner: &PackageOwner,
    allowed: u64,
) -> Result<Vec<Diagnostic>, crate::PipelineError> {
    let facts = facts::read(module.program, module.arena, module.interner);
    let mut needed: Vec<(u64, String, SourceRange)> = Vec::new();

    for (specifier, range) in &facts.dependencies {
        if leaves_the_package(specifier) {
            let mask = derivation.imported(module.path, specifier)?.load;
            needed.push((mask, format!("importing {specifier}"), *range));
        }
    }

    let declared = facts.declarations.values().flat_map(|d| &d.uses);
    let uses = declared
        .chain(&facts.load.uses)
        .chain(facts.exported.values());
    for used in uses {
        let Target::Imported(binding) = &used.target else {
            continue;
        };
        if !leaves_the_package(&binding.source) {
            continue;
        }
        let mask = derivation
            .imported(module.path, &binding.source)?
            .of(binding.member.as_deref());
        let what = match &binding.member {
            Some(member) => format!("`{member}` from {}", binding.source),
            None => binding.source.clone(),
        };
        needed.push((mask, what, used.range));
    }
    needed.sort_by_key(|(_, _, range)| range.start.offset);

    let mut diagnostics = Vec::new();
    let mut missing = 0;
    for capability in Capability::ALL {
        let Some((_, what, range)) = needed
            .iter()
            .find(|(mask, _, _)| mask & capability.bit() != 0 && allowed & capability.bit() == 0)
        else {
            continue;
        };
        missing |= capability.bit();
        let permissions: Vec<String> = Capability::ALL
            .iter()
            .filter(|c| (allowed | missing) & c.bit() != 0)
            .map(|c| format!("\"{}\"", c.name()))
            .collect();
        diagnostics.push(
            Diagnostic::error(
                ErrorCode::CapabilityViolation,
                format!(
                    "package '{}' is not allowed {}: it needs it for {what}. To authorize it, write `{} = [{}]` under [permissions] in vn.toml",
                    owner.name,
                    capability.name(),
                    owner.name,
                    permissions.join(", ")
                ),
            )
            .with_range(*range),
        );
    }
    Ok(diagnostics)
}

fn leaves_the_package(specifier: &str) -> bool {
    match ImportSpecifier::parse(specifier) {
        ImportSpecifier::Relative(_) => false,
        ImportSpecifier::Stdlib(_)
        | ImportSpecifier::Core(_)
        | ImportSpecifier::Runtime(_)
        | ImportSpecifier::Package(_) => true,
    }
}
