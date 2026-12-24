use crate::exec::ctx::ExecCtx;
use crate::heap::HeapObj;
use crate::value::VmValue;
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;
use std::borrow::Cow;
use vn_types::NativeCtx;

use fast::fast_parse_json;
use serde_parse::VmVisitor;
use stringify::{value_estimate_capacity, write_json_vm};

impl ExecCtx {
    pub(crate) fn json_parse(&mut self, text: &str) -> Result<VmValue, String> {
        if let Some(val) = fast_parse_json(self, text) {
            return Ok(val);
        }
        let mut deserializer = serde_json::Deserializer::from_str(text);
        let value = deserializer
            .deserialize_any(VmVisitor(self))
            .map_err(|e| format!("JSON.parse: {e}"))?;
        deserializer.end().map_err(|e| format!("JSON.parse: {e}"))?;
        Ok(value)
    }

    pub(crate) fn json_stringify(&self, value: VmValue) -> Result<String, String> {
        let mut out = String::new();
        self.write_json(value, &mut out)?;
        Ok(out)
    }

    pub(crate) fn json_text(&mut self, value: VmValue) -> Result<VmValue, String> {
        let mut out = std::mem::take(&mut self.json_scratch);
        out.clear();
        let text = self
            .write_json(value, &mut out)
            .map(|()| self.heap.alloc_str_dynamic(&out));
        if out.capacity() <= KEPT_SCRATCH {
            self.json_scratch = out;
        }
        text
    }

    fn write_json(&self, value: VmValue, out: &mut String) -> Result<(), String> {
        out.reserve(value_estimate_capacity(self, value));
        write_json_vm(self, value, out, 0);
        match stringify::take_fault() {
            Some(fault) => Err(format!("JSON.stringify: {fault}")),
            None => Ok(()),
        }
    }
}

mod fast;
mod number;
mod serde_parse;
mod stringify;
mod typed;

pub(crate) struct CacheEntry {
    pub(super) keys: std::rc::Rc<Vec<String>>,
    pub(super) shape: std::rc::Rc<vn_types::Shape>,
    pub(super) tokens: Vec<Option<Box<[u8]>>>,
}

impl CacheEntry {
    pub(super) fn new(keys: Vec<String>, shape: std::rc::Rc<vn_types::Shape>) -> Self {
        let tokens = keys.iter().map(|key| key_token(key)).collect();
        CacheEntry {
            keys: std::rc::Rc::new(keys),
            shape,
            tokens,
        }
    }
}

pub(super) const MAX_NESTING: usize = 128;
const KEPT_SCRATCH: usize = 64 * 1024;
pub(super) const JSON_SHAPE_CAP: usize = 64;

pub(super) fn key_token(key: &str) -> Option<Box<[u8]>> {
    let verbatim = key.bytes().all(|b| b >= 0x20 && b != b'"' && b != b'\\');
    verbatim.then(|| format!("\"{key}\":").into_bytes().into_boxed_slice())
}

pub(crate) struct DeclaredObject {
    pub(super) tokens: Box<[Option<Box<[u8]>>]>,
    pub(crate) shape: std::rc::Rc<vn_types::Shape>,
}
