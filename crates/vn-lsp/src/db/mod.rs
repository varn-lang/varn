use std::sync::Arc;

use dashmap::DashMap;
use vn_sem::output::Interrupt;

#[derive(Clone)]
pub struct Buffer {
    pub text: Arc<str>,
    pub interrupt: Interrupt,
}

#[derive(Default)]
pub struct Documents {
    buffers: DashMap<String, Buffer>,
}

impl Documents {
    pub fn open(&self, uri: &str, text: &str) -> Interrupt {
        let interrupt = Interrupt::default();
        let buffer = Buffer {
            text: Arc::from(text),
            interrupt: interrupt.clone(),
        };
        if let Some(superseded) = self.buffers.insert(uri.to_owned(), buffer) {
            superseded.interrupt.request();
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
        }
    }
}
