use std::sync::Arc;
use vn_modules::library::Distribution;
use vn_modules::project::{Anchor, Project};

use crate::{ModuleResolver, PipelineError};

pub struct Session {
    distribution: Distribution,
    project: Project,
    resolver: Arc<ModuleResolver>,
}

impl Session {
    pub fn open(distribution: Distribution, anchor: Anchor<'_>) -> Result<Session, PipelineError> {
        let project = Project::discover(anchor).map_err(PipelineError::Project)?;
        Ok(Session::of(distribution, project))
    }

    pub fn of(distribution: Distribution, project: Project) -> Session {
        let resolver = Arc::new(ModuleResolver::new(distribution.clone()));
        Session {
            distribution,
            project,
            resolver,
        }
    }

    pub fn detached(distribution: Distribution) -> Session {
        Session::of(distribution, Project::detached())
    }

    pub fn overlaid(self, overlay: Box<dyn vn_modules::loader::ModuleLoader>) -> Session {
        let registry =
            vn_modules::loader::overlaid_registry(Arc::clone(&self.distribution.library), overlay);
        let resolver = Arc::new(ModuleResolver::with_registry(
            self.distribution.clone(),
            registry,
        ));
        Session { resolver, ..self }
    }

    pub fn isolated(&self) -> Session {
        Session::of(self.distribution.clone(), self.project.clone())
    }

    pub fn distribution(&self) -> &Distribution {
        &self.distribution
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn resolver(&self) -> &ModuleResolver {
        &self.resolver
    }

    pub fn required_capabilities(
        &self,
        source: &crate::Source,
    ) -> Result<Vec<String>, PipelineError> {
        crate::module_precompile::required_capabilities(
            &self.resolver,
            source.text(),
            source.path(),
        )
    }

    pub fn package_authority(
        &self,
        project_root: &std::path::Path,
        package: &str,
    ) -> Result<crate::PackageAuthority, PipelineError> {
        crate::authority::report::of_package(&self.resolver, project_root, package)
    }

    pub fn shared_resolver(&self) -> Arc<ModuleResolver> {
        Arc::clone(&self.resolver)
    }
}
