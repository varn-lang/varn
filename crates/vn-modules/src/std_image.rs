use crate::artifact::{
    read_header, write_artifact, ArtifactClass, ArtifactKind, Identity, ARTIFACT_HEADER_LEN,
};
use std::borrow::Cow;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Mutex, OnceLock};
use vn_core::fingerprint::fingerprint;

pub struct ImageModule<'a> {
    pub id: &'a str,
    pub path: &'a str,
    pub pure: bool,
    pub interface: &'a [u8],
    pub bytecode: &'a [u8],
    pub templates: &'a [u8],
    pub source: &'a str,
    pub inputs: u64,
    pub imports: &'a str,
}

#[derive(Clone, Copy)]
pub struct ModuleHeader {
    pub id: &'static str,
    pub path: &'static str,
    pub pure: bool,
}

enum Backing {
    Memory(&'static [u8]),
    File {
        file: Mutex<std::fs::File>,
        start: u64,
    },
}

impl Backing {
    fn read(&self, at: u64, len: usize) -> Result<Cow<'static, [u8]>, String> {
        match self {
            Self::Memory(bytes) => {
                let at = at as usize;
                bytes
                    .get(at..at + len)
                    .map(Cow::Borrowed)
                    .ok_or_else(|| "std image section out of bounds".to_owned())
            }
            Self::File { file, start } => {
                let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
                let mut buffer = vec![0u8; len];
                file.seek(SeekFrom::Start(start + at))
                    .and_then(|_| file.read_exact(&mut buffer))
                    .map_err(|e| format!("cannot read the std image: {e}"))?;
                Ok(Cow::Owned(buffer))
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Sections {
    interface: &'static [u8],
    bytecode: &'static [u8],
    templates: &'static [u8],
    source: &'static str,
}

struct Entry {
    header: ModuleHeader,
    inputs: u64,
    imports: &'static str,
    block_at: u64,
    lengths: [u32; 4],
    sum: u64,
    sections: OnceLock<Option<Sections>>,
}

struct CoreBlock {
    at: u64,
    len: u32,
    sum: u64,
    bytes: OnceLock<Option<&'static [u8]>>,
}

pub struct StdImage {
    pub identity: u64,
    pub std_version: &'static str,
    pub host_api_version: u32,
    entries: Vec<Entry>,
    core: CoreBlock,
    backing: Backing,
    total_len: u64,
}

const ENTRY_WORDS: usize = 17;
const FLAG_PURE: u32 = 1;
const LEAD_WORDS: usize = 9;

impl StdImage {
    pub fn parse(toolchain: Identity, bytes: &'static [u8]) -> Result<Self, String> {
        let total_len = bytes.len() as u64;
        Self::open(toolchain, Backing::Memory(bytes), total_len)
    }

    pub fn open_file(
        toolchain: Identity,
        file: std::fs::File,
        start: u64,
        len: u64,
    ) -> Result<Self, String> {
        Self::open(
            toolchain,
            Backing::File {
                file: Mutex::new(file),
                start,
            },
            len,
        )
    }

    fn open(toolchain: Identity, backing: Backing, total_len: u64) -> Result<Self, String> {
        let invalid = |e: String| format!("invalid std image: {e}");
        let header = backing.read(0, ARTIFACT_HEADER_LEN + 4).map_err(invalid)?;
        let identity = read_header(toolchain, ArtifactKind::StdImage, &header)
            .map_err(|e| invalid(e.to_string()))?;
        let directory_len = u32::from_le_bytes([
            header[ARTIFACT_HEADER_LEN],
            header[ARTIFACT_HEADER_LEN + 1],
            header[ARTIFACT_HEADER_LEN + 2],
            header[ARTIFACT_HEADER_LEN + 3],
        ]) as usize;
        let payload_at = ARTIFACT_HEADER_LEN as u64;
        let directory: &'static [u8] = match backing
            .read(payload_at + 4, directory_len + 8)
            .map_err(invalid)?
        {
            Cow::Borrowed(bytes) => bytes,
            Cow::Owned(bytes) => Box::leak(bytes.into_boxed_slice()),
        };
        let (directory, sum) = directory.split_at(directory_len);
        if fingerprint(directory).to_le_bytes() != sum {
            return Err(invalid("the directory checksum does not match".to_owned()));
        }
        let mut cursor = Cursor { directory, at: 0 };
        let host_api_version = cursor.word()?;
        let count = cursor.word()? as usize;
        let (version_off, version_len) = (cursor.word()?, cursor.word()?);
        let std_version = cursor.str_at(version_off, version_len)?;
        let payload_start = payload_at;
        let core = CoreBlock {
            at: payload_start + pair(cursor.word()?, cursor.word()?),
            len: cursor.word()?,
            sum: pair(cursor.word()?, cursor.word()?),
            bytes: OnceLock::new(),
        };
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            let mut w = [0u32; ENTRY_WORDS];
            for slot in &mut w {
                *slot = cursor.word()?;
            }
            entries.push(Entry {
                header: ModuleHeader {
                    id: cursor.str_at(w[0], w[1])?,
                    path: cursor.str_at(w[2], w[3])?,
                    pure: w[4] & FLAG_PURE != 0,
                },
                inputs: pair(w[5], w[6]),
                imports: cursor.str_at(w[7], w[8])?,
                block_at: payload_start + pair(w[9], w[10]),
                lengths: [w[11], w[12], w[13], w[14]],
                sum: pair(w[15], w[16]),
                sections: OnceLock::new(),
            });
        }
        if !entries.windows(2).all(|p| p[0].header.id < p[1].header.id) {
            return Err("std image module table is not sorted".to_owned());
        }
        Ok(Self {
            identity,
            std_version,
            host_api_version,
            entries,
            core,
            backing,
            total_len,
        })
    }

    pub fn core_snapshot(&self) -> Option<&'static [u8]> {
        *self.core.bytes.get_or_init(|| {
            let read = self
                .backing
                .read(self.core.at, self.core.len as usize)
                .and_then(|bytes| {
                    let bytes: &'static [u8] = match bytes {
                        Cow::Borrowed(bytes) => bytes,
                        Cow::Owned(bytes) => Box::leak(bytes.into_boxed_slice()),
                    };
                    if fingerprint(bytes) == self.core.sum {
                        Ok(bytes)
                    } else {
                        Err("the checksum does not match".to_owned())
                    }
                });
            match read {
                Ok(bytes) => Some(bytes),
                Err(reason) => {
                    eprintln!("[Varn] the sealed standard library is damaged at the core snapshot: {reason}");
                    None
                }
            }
        })
    }

    pub fn envelope(&self) -> Result<Cow<'static, [u8]>, String> {
        self.backing.read(0, self.total_len as usize)
    }

    pub fn module(&self, id: &str) -> Option<ImageModule<'static>> {
        let entry = self
            .entries
            .binary_search_by(|e| e.header.id.cmp(id))
            .ok()
            .map(|i| &self.entries[i])?;
        let sections = (*entry.sections.get_or_init(|| match self.load(entry) {
            Ok(sections) => Some(sections),
            Err(reason) => {
                eprintln!(
                    "[Varn] the sealed standard library is damaged at {}: {reason}",
                    entry.header.id
                );
                None
            }
        }))?;
        Some(ImageModule {
            id: entry.header.id,
            path: entry.header.path,
            pure: entry.header.pure,
            interface: sections.interface,
            bytecode: sections.bytecode,
            templates: sections.templates,
            source: sections.source,
            inputs: entry.inputs,
            imports: entry.imports,
        })
    }

    fn load(&self, entry: &Entry) -> Result<Sections, String> {
        let len: usize = entry.lengths.iter().map(|&l| l as usize).sum();
        let block: &'static [u8] = match self.backing.read(entry.block_at, len)? {
            Cow::Borrowed(bytes) => bytes,
            Cow::Owned(bytes) => Box::leak(bytes.into_boxed_slice()),
        };
        if fingerprint(block) != entry.sum {
            return Err("the checksum does not match".to_owned());
        }
        let (interface, rest) = block.split_at(entry.lengths[0] as usize);
        let (bytecode, rest) = rest.split_at(entry.lengths[1] as usize);
        let (templates, source) = rest.split_at(entry.lengths[2] as usize);
        let source =
            std::str::from_utf8(source).map_err(|_| "the source is not utf-8".to_owned())?;
        Ok(Sections {
            interface,
            bytecode,
            templates,
            source,
        })
    }

    pub fn headers(&self) -> impl Iterator<Item = ModuleHeader> + '_ {
        self.entries.iter().map(|e| e.header)
    }
}

fn pair(low: u32, high: u32) -> u64 {
    u64::from(low) | (u64::from(high) << 32)
}

struct Cursor {
    directory: &'static [u8],
    at: usize,
}

impl Cursor {
    fn word(&mut self) -> Result<u32, String> {
        let end = self.at + 4;
        let raw = self
            .directory
            .get(self.at..end)
            .ok_or("std image truncated")?;
        self.at = end;
        Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }

    fn str_at(&self, off: u32, len: u32) -> Result<&'static str, String> {
        let (off, len) = (off as usize, len as usize);
        let bytes = self
            .directory
            .get(off..off + len)
            .ok_or_else(|| "std image string out of bounds".to_owned())?;
        std::str::from_utf8(bytes).map_err(|_| "std image string is not utf-8".to_owned())
    }
}

pub fn write_image(
    toolchain: Identity,
    std_version: &str,
    host_api_version: u32,
    core_snapshot: &[u8],
    mut modules: Vec<ImageModule<'_>>,
) -> Vec<u8> {
    modules.sort_by(|a, b| a.id.cmp(b.id));
    let words_len = (LEAD_WORDS + modules.len() * ENTRY_WORDS) * 4;
    let mut strings: Vec<u8> = Vec::new();
    let mut place = |text: &str| -> [u32; 2] {
        let at = (words_len + strings.len()) as u32;
        strings.extend_from_slice(text.as_bytes());
        [at, text.len() as u32]
    };
    let version = place(std_version);
    let mut words: Vec<u32> = vec![
        host_api_version,
        modules.len() as u32,
        version[0],
        version[1],
        0,
        0,
        core_snapshot.len() as u32,
        fingerprint(core_snapshot) as u32,
        (fingerprint(core_snapshot) >> 32) as u32,
    ];
    let mut blocks: Vec<u8> = Vec::new();
    blocks.extend_from_slice(core_snapshot);
    let mut rows: Vec<[u32; ENTRY_WORDS]> = Vec::with_capacity(modules.len());
    let mut block_offsets = Vec::with_capacity(modules.len());
    for m in &modules {
        let id = place(m.id);
        let path = place(m.path);
        let imports = place(m.imports);
        let lengths = [
            m.interface.len() as u32,
            m.bytecode.len() as u32,
            m.templates.len() as u32,
            m.source.len() as u32,
        ];
        let start = blocks.len();
        blocks.extend_from_slice(m.interface);
        blocks.extend_from_slice(m.bytecode);
        blocks.extend_from_slice(m.templates);
        blocks.extend_from_slice(m.source.as_bytes());
        let sum = fingerprint(&blocks[start..]);
        block_offsets.push(start as u64);
        rows.push([
            id[0],
            id[1],
            path[0],
            path[1],
            if m.pure { FLAG_PURE } else { 0 },
            m.inputs as u32,
            (m.inputs >> 32) as u32,
            imports[0],
            imports[1],
            0,
            0,
            lengths[0],
            lengths[1],
            lengths[2],
            lengths[3],
            sum as u32,
            (sum >> 32) as u32,
        ]);
    }
    let directory_len = words_len + strings.len();
    let blocks_at = (4 + directory_len + 8) as u64;
    words[4] = blocks_at as u32;
    words[5] = (blocks_at >> 32) as u32;
    for (row, offset) in rows.iter_mut().zip(&block_offsets) {
        let absolute = blocks_at + offset;
        row[9] = absolute as u32;
        row[10] = (absolute >> 32) as u32;
        words.extend_from_slice(row);
    }
    let mut directory = Vec::with_capacity(directory_len);
    for w in words {
        directory.extend_from_slice(&w.to_le_bytes());
    }
    directory.extend_from_slice(&strings);
    let mut payload = Vec::with_capacity(blocks_at as usize + blocks.len());
    payload.extend_from_slice(&(directory.len() as u32).to_le_bytes());
    payload.extend_from_slice(&directory);
    payload.extend_from_slice(&fingerprint(&directory).to_le_bytes());
    payload.extend_from_slice(&blocks);
    write_artifact(
        toolchain,
        ArtifactKind::StdImage,
        ArtifactClass::Portable,
        &payload,
    )
}
