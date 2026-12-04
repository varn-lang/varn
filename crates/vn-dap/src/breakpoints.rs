use std::collections::BTreeMap;
use std::rc::Rc;

use vn_runtime::debug::{self, SharedDebug};
use vn_types::FunctionProto;

#[derive(Default)]
pub struct Breakpoints {
    protos: Vec<Rc<FunctionProto>>,
    wanted: BTreeMap<String, Vec<u32>>,
    session: Option<SharedDebug>,
}

impl Breakpoints {
    pub fn bind(&mut self, protos: Vec<Rc<FunctionProto>>, session: SharedDebug) {
        self.protos = protos;
        self.session = Some(session);
        self.refresh();
    }

    pub fn set(&mut self, path: &str, lines: &[u32]) -> Vec<bool> {
        let canonical = canonical_path(path);
        if lines.is_empty() {
            self.wanted.remove(&canonical);
        } else {
            self.wanted.insert(canonical.clone(), lines.to_vec());
        }
        self.refresh();
        lines
            .iter()
            .map(|line| {
                self.protos_of(&canonical)
                    .any(|proto| !debug::pcs_for_line(proto, *line).is_empty())
            })
            .collect()
    }

    fn protos_of<'a>(&'a self, path: &'a str) -> impl Iterator<Item = &'a Rc<FunctionProto>> {
        self.protos
            .iter()
            .filter(move |proto| canonical_path(&proto.chunk.source_file) == path)
    }

    fn refresh(&self) {
        let Some(session) = &self.session else {
            return;
        };
        let mut entries = Vec::new();
        for (path, lines) in &self.wanted {
            for proto in self.protos_of(path) {
                let ptr = Rc::as_ptr(proto) as usize;
                for line in lines {
                    for pc in debug::pcs_for_line(proto, *line) {
                        entries.push((ptr, pc));
                    }
                }
            }
        }
        session.borrow_mut().breaks = Some(debug::build_break_table(&entries));
    }
}

fn canonical_path(path: &str) -> String {
    std::path::Path::new(path)
        .canonicalize()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_owned())
}
