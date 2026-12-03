use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use vn_modules::std_root::{self, TreeModule};

const MTIME_RACY_WINDOW: Duration = Duration::from_secs(2);
const MANIFEST_EXTENSION: &str = "stamps";

struct Entry {
    len: u64,
    modified_ns: u64,
    content: u64,
}

#[derive(Default)]
struct Manifest {
    written_ns: u64,
    entries: BTreeMap<String, Entry>,
}

impl Manifest {
    fn read(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let (compiler, written) = lines.next()?.split_once(' ')?;
        if compiler.parse::<u32>().ok()? != vn_modules::artifact::compiler_identity() {
            return None;
        }
        let mut entries = BTreeMap::new();
        for line in lines {
            let mut fields = line.split('\t');
            let path = fields.next()?.to_owned();
            let entry = Entry {
                len: fields.next()?.parse().ok()?,
                modified_ns: fields.next()?.parse().ok()?,
                content: fields.next()?.parse().ok()?,
            };
            entries.insert(path, entry);
        }
        Some(Self {
            written_ns: written.parse().ok()?,
            entries,
        })
    }

    fn render(&self) -> String {
        let mut text = format!(
            "{} {}\n",
            vn_modules::artifact::compiler_identity(),
            self.written_ns
        );
        for (path, e) in &self.entries {
            text.push_str(&format!(
                "{path}\t{}\t{}\t{}\n",
                e.len, e.modified_ns, e.content
            ));
        }
        text
    }

    fn content_of(&self, module: &TreeModule) -> Option<u64> {
        let racy = MTIME_RACY_WINDOW.as_nanos() as u64;
        self.entries
            .get(&module.path)
            .filter(|e| {
                e.len == module.len
                    && e.modified_ns == module.modified_ns
                    && e.modified_ns.saturating_add(racy) < self.written_ns
            })
            .map(|e| e.content)
    }
}

fn now_ns() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

pub fn tree_stamp(root: &Path, cache_dir: &Path) -> u64 {
    let root_key = vn_core::fingerprint::fingerprint(root.to_string_lossy().as_bytes());
    let manifest_path = cache_dir.join(format!("std.{root_key:016x}.{MANIFEST_EXTENSION}"));
    let known = Manifest::read(&manifest_path);
    let mut next = Manifest {
        written_ns: now_ns(),
        entries: BTreeMap::new(),
    };
    let mut rehashed = false;
    let mut stamp = vn_modules::artifact::compiler_identity()
        .to_le_bytes()
        .to_vec();
    for module in std_root::tree_modules(root) {
        let content = match known.content_of(&module) {
            Some(content) => content,
            None => {
                let Ok(bytes) = std::fs::read(root.join(&module.path)) else {
                    continue;
                };
                rehashed = true;
                vn_core::fingerprint::fingerprint(&bytes)
            }
        };
        stamp.extend_from_slice(module.path.as_bytes());
        stamp.extend_from_slice(&module.len.to_le_bytes());
        stamp.extend_from_slice(&content.to_le_bytes());
        let entry = Entry {
            len: module.len,
            modified_ns: module.modified_ns,
            content,
        };
        next.entries.insert(module.path, entry);
    }
    if (rehashed || next.entries.len() != known.entries.len())
        && std::fs::create_dir_all(cache_dir).is_ok()
        && let Err(e) =
            vn_modules::artifact::write_artifact_file(&manifest_path, next.render().as_bytes())
    {
        vn_core::term::terminal::error(format!(
            "cannot store the std stamp manifest at {}: {e}",
            manifest_path.display()
        ));
    }
    vn_core::fingerprint::fingerprint(&stamp)
}
