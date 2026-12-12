use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const MAGIC_LEN: usize = 4;
const TRAILER_LEN: u64 = 12;

pub struct Region {
    pub file: std::fs::File,
    pub start: u64,
    pub len: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attachment {
    AotProgram,
    StdImage,
}

impl Attachment {
    fn magic(self) -> &'static [u8; MAGIC_LEN] {
        match self {
            Self::AotProgram => b"VEXE",
            Self::StdImage => b"VSTD",
        }
    }

    pub fn read(self, executable: &Path) -> Result<Option<Vec<u8>>, String> {
        let fail = |e: std::io::Error| format!("cannot read '{}': {e}", executable.display());
        let mut file = std::fs::File::open(executable).map_err(fail)?;
        let length = file.metadata().map_err(fail)?.len();
        let Some((start, payload)) = self.locate(&mut file, length)? else {
            return Ok(None);
        };
        let mut bytes = vec![0u8; payload];
        file.seek(SeekFrom::Start(start))
            .and_then(|_| file.read_exact(&mut bytes))
            .map_err(fail)?;
        Ok(Some(bytes))
    }

    pub fn region(self, executable: &Path) -> Result<Option<Region>, String> {
        let fail = |e: std::io::Error| format!("cannot read '{}': {e}", executable.display());
        let mut file = std::fs::File::open(executable).map_err(fail)?;
        let length = file.metadata().map_err(fail)?.len();
        Ok(self.locate(&mut file, length)?.map(|(start, len)| Region {
            file,
            start,
            len: len as u64,
        }))
    }

    pub fn write(self, host: &Path, out: &Path, payload: &[u8]) -> Result<(), String> {
        let mut bytes =
            std::fs::read(host).map_err(|e| format!("cannot read '{}': {e}", host.display()))?;
        let length = bytes.len() as u64;
        if let Some((start, _)) = self.locate(&mut std::io::Cursor::new(&bytes), length)? {
            bytes.truncate(start as usize);
        }
        bytes.extend_from_slice(payload);
        bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        bytes.extend_from_slice(self.magic());
        std::fs::write(out, bytes).map_err(|e| format!("cannot write '{}': {e}", out.display()))?;
        make_executable(out)
    }

    fn locate(
        self,
        source: &mut (impl Read + Seek),
        length: u64,
    ) -> Result<Option<(u64, usize)>, String> {
        if length < TRAILER_LEN {
            return Ok(None);
        }
        let mut size = [0u8; 8];
        let mut magic = [0u8; MAGIC_LEN];
        source
            .seek(SeekFrom::Start(length - TRAILER_LEN))
            .and_then(|_| source.read_exact(&mut size))
            .and_then(|()| source.read_exact(&mut magic))
            .map_err(|e| format!("cannot read the trailer: {e}"))?;
        if &magic != self.magic() {
            return Ok(None);
        }
        let payload = u64::from_le_bytes(size);
        let start = (length - TRAILER_LEN)
            .checked_sub(payload)
            .ok_or_else(|| "the trailer announces more bytes than the file has".to_owned())?;
        Ok(Some((start, payload as usize)))
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("cannot mark '{}' executable: {e}", path.display()))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}
