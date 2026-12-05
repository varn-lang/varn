use std::sync::Arc;

use dashmap::DashMap;
use vn_core::ModuleId;
use vn_modules::loader::{LoadError, ModuleLoader, ModuleSource, Provenance};
use vn_sem::output::Interrupt;

use crate::document::uri_to_path;

pub fn module_path(uri: &str) -> String {
    vn_modules::canonical_or_original(std::path::Path::new(&uri_to_path(uri)))
}

#[derive(Clone)]
pub struct Buffer {
    pub text: Arc<str>,
    pub interrupt: Interrupt,
}

#[derive(Default)]
pub struct Documents {
    buffers: DashMap<String, Buffer>,
    modules: DashMap<String, String>,
}

impl Documents {
    pub fn open(&self, uri: &str, text: &str) -> Interrupt {
        let interrupt = Interrupt::default();
        let buffer = Buffer {
            text: Arc::from(text),
            interrupt: interrupt.clone(),
        };
        match self.buffers.insert(uri.to_owned(), buffer) {
            Some(superseded) => superseded.interrupt.request(),
            None => {
                self.modules.insert(module_path(uri), uri.to_owned());
            }
        }
        interrupt
    }

    pub fn edit(&self, uri: &str, edit: impl FnOnce(&mut String)) -> Option<Interrupt> {
        let mut text = self.text(uri)?.as_ref().to_owned();
        edit(&mut text);
        Some(self.open(uri, &text))
    }

    pub fn snapshot(&self, uri: &str) -> Option<Buffer> {
        self.buffers.get(uri).map(|buffer| buffer.clone())
    }

    pub fn text(&self, uri: &str) -> Option<Arc<str>> {
        self.buffers.get(uri).map(|buffer| Arc::clone(&buffer.text))
    }

    pub fn close(&self, uri: &str) {
        if let Some((_, closed)) = self.buffers.remove(uri) {
            closed.interrupt.request();
            self.modules.retain(|_, open| open != uri);
        }
    }

    pub fn uri_of(&self, module: &str) -> Option<String> {
        self.modules.get(module).map(|uri| uri.clone())
    }
}

pub struct Overlay(pub Arc<Documents>);

impl ModuleLoader for Overlay {
    fn source(&self, id: &ModuleId) -> Result<ModuleSource, LoadError> {
        let missing = || LoadError::NotFound { id: id.clone() };
        let ModuleId::Local(path) = id else {
            return Err(missing());
        };
        let uri = self.0.uri_of(path).ok_or_else(missing)?;
        let text = self.0.text(&uri).ok_or_else(missing)?;
        Ok(ModuleSource {
            id: id.clone(),
            text,
            provenance: Provenance::Memory,
            interface: None,
            bytecode: None,
        })
    }
}
