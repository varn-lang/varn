mod derive;
mod facts;
pub(crate) mod report;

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

struct Need {
    mask: u64,
    what: String,
    range: SourceRange,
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
        let refused = refusals(&owner, allowed, &needs_of(&mut derivation, module)?);
        if !refused.is_empty() {
            let mut bag = DiagnosticBag::new();
            for diagnostic in refused {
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

pub(crate) fn required(
    session: &crate::ModuleResolver,
    modules: &[Module],
) -> Result<Vec<String>, crate::PipelineError> {
    let mut derivation = Derivation::new(session);
    let mut mask = 0;
    for module in modules {
        for need in needs_of(&mut derivation, module)? {
            mask |= need.mask;
        }
    }
    let mut names = names_of(mask);
    names.sort();
    Ok(names)
}

fn names_of(mask: u64) -> Vec<String> {
    Capability::ALL
        .iter()
        .filter(|capability| mask & capability.bit() != 0)
        .map(|capability| capability.name().to_string())
        .collect()
}

fn manifest_stamp(project_root: &Path) -> Option<(String, u64)> {
    let path = project_root.join(MANIFEST_FILE);
    let text = std::fs::read(&path).ok()?;
    Some((
        vn_core::paths::portable_path(&path.to_string_lossy()),
        vn_core::fingerprint::fingerprint(&text),
    ))
}

fn needs_of(
    derivation: &mut Derivation,
    module: &Module,
) -> Result<Vec<Need>, crate::PipelineError> {
    let facts = facts::read(module.program, module.arena, module.interner);
    let mut needs = Vec::new();

    for (specifier, range) in &facts.dependencies {
        if leaves_the_package(specifier) {
            needs.push(Need {
                mask: derivation.imported(module.path, specifier)?.load,
                what: format!("importing {specifier}"),
                range: *range,
            });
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
        needs.push(Need {
            mask: derivation
                .imported(module.path, &binding.source)?
                .of(binding.member.as_deref()),
            what: match &binding.member {
                Some(member) => format!("`{member}` from {}", binding.source),
                None => binding.source.clone(),
            },
            range: used.range,
        });
    }
    needs.sort_by_key(|need| need.range.start.offset);
    Ok(needs)
}

fn refusals(owner: &PackageOwner, allowed: u64, needs: &[Need]) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let mut missing = 0;
    for capability in Capability::ALL {
        let Some(need) = needs
            .iter()
            .find(|need| need.mask & capability.bit() != 0 && allowed & capability.bit() == 0)
        else {
            continue;
        };
        missing |= capability.bit();
        let permissions: Vec<String> = names_of(allowed | missing)
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect();
        diagnostics.push(
            Diagnostic::error(
                ErrorCode::CapabilityViolation,
                format!(
                    "package '{}' is not allowed {}: it needs it for {}. To authorize it, write `{} = [{}]` under [permissions] in vn.toml",
                    owner.name,
                    capability.name(),
                    need.what,
                    owner.name,
                    permissions.join(", ")
                ),
            )
            .with_range(need.range),
        );
    }
    diagnostics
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
