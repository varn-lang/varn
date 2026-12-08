use std::sync::Arc;
use vn_modules::artifact::Toolchain;
use vn_modules::project::{Anchor, Project};

use crate::{ModuleResolver, PipelineError};

pub struct Session {
    toolchain: Toolchain,
    project: Project,
    resolver: Arc<ModuleResolver>,
}

impl Session {
    pub fn open(toolchain: Toolchain, anchor: Anchor<'_>) -> Result<Session, PipelineError> {
        let project = Project::discover(anchor).map_err(PipelineError::Project)?;
        Ok(Session::of(toolchain, project))
    }

    pub fn of(toolchain: Toolchain, project: Project) -> Session {
        Session {
            toolchain,
            project,
            resolver: Arc::new(ModuleResolver::new(toolchain.frontend)),
        }
    }

    pub fn detached(toolchain: Toolchain) -> Session {
        Session::of(toolchain, Project::detached())
    }

    pub fn overlaid(self, overlay: Box<dyn vn_modules::loader::ModuleLoader>) -> Session {
        let registry = vn_modules::loader::overlaid_registry(overlay);
        Session {
            toolchain: self.toolchain,
            project: self.project,
            resolver: Arc::new(ModuleResolver::with_registry(
                self.toolchain.frontend,
                registry,
            )),
        }
    }

    pub fn isolated(&self) -> Session {
        Session::of(self.toolchain, self.project.clone())
    }

    pub fn toolchain(&self) -> Toolchain {
        self.toolchain
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn resolver(&self) -> &ModuleResolver {
        &self.resolver
    }

    pub fn shared_resolver(&self) -> Arc<ModuleResolver> {
        Arc::clone(&self.resolver)
    }
}
