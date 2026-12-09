use std::collections::BTreeSet;
use std::path::Path;
use vn_core::sandbox::Capability;
use vn_core::ImportSpecifier;
use vn_modules::project::{ENV_DIR_NAME, MODULES_DIR_NAME};
use vn_sem::resolver::ImportResolver;

use super::derive::Derivation;
use super::{grants_of, names_of, needs_of, Module};

pub struct Reason {
    pub capability: &'static str,
    pub what: String,
    pub file: String,
    pub line: u32,
}

pub struct PackageAuthority {
    pub package: String,
    pub missing: Vec<Reason>,
    pub permissions: Vec<String>,
}

pub(crate) fn of_package(
    session: &crate::ModuleResolver,
    project_root: &Path,
    package: &str,
) -> Result<PackageAuthority, crate::PipelineError> {
    let root = vn_modules::canonical_or_original(
        &project_root
            .join(ENV_DIR_NAME)
            .join(MODULES_DIR_NAME)
            .join(package),
    );
    let allowed = grants_of(project_root)?.get(package).copied().unwrap_or(0);
    let mut derivation = Derivation::new(session);
    let mut pending: Vec<String> = vn_modules::public_entries(Path::new(&root))?;
    let mut seen = BTreeSet::new();
    let mut found = 0;
    let mut missing = Vec::new();

    while let Some(path) = pending.pop() {
        if !seen.insert(path.clone()) {
            continue;
        }
        let source = session
            .read_text(&path)
            .map_err(|e| format!("cannot read module '{path}': {e}"))?;
        let (program, arena, interner) = crate::stages::quiet_parse::parse_module(&source, &path)?;
        let module = Module {
            path: &path,
            source: &source,
            program: &program,
            arena: &arena,
            interner: &interner,
        };
        for need in needs_of(&mut derivation, &module)? {
            for capability in Capability::ALL {
                let bit = capability.bit();
                if need.mask & bit != 0 && (allowed | found) & bit == 0 {
                    found |= bit;
                    missing.push(Reason {
                        capability: capability.name(),
                        what: need.what.clone(),
                        file: path
                            .strip_prefix(&root)
                            .unwrap_or(&path)
                            .trim_start_matches('/')
                            .to_string(),
                        line: need.range.start.line,
                    });
                }
            }
        }
        let directory = Path::new(&path).parent().unwrap_or_else(|| Path::new("."));
        for (specifier, _) in super::facts::read(&program, &arena, &interner).dependencies {
            if matches!(
                ImportSpecifier::parse(&specifier),
                ImportSpecifier::Relative(_)
            ) && let Some(target) = crate::module_precompile::resolve_import_specifier(
                session.library(),
                &specifier,
                directory,
            )? {
                pending.push(target);
            }
        }
    }

    missing.sort_by_key(|reason| reason.capability);
    Ok(PackageAuthority {
        package: package.to_string(),
        permissions: names_of(allowed | found),
        missing,
    })
}
