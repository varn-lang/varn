use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use vn_jit_image::CodeImage;
use vn_modules::artifact::{
    read_artifact, write_artifact, ArtifactClass, ArtifactKind, Identity, MAGIC_VEXE,
};
use vn_types::capabilities::CapabilitySet;
use vn_types::FunctionProto;

const TRAILER_LEN: u64 = 12;

#[derive(Serialize, Deserialize)]
pub struct AotBundle {
    pub entry: String,
    pub modules: BTreeMap<String, FunctionProto>,
    pub required_native_modules: Vec<String>,
    pub target: String,
    pub layout_hash: u64,
    pub capabilities: CapabilitySet,
    pub images: Vec<(u64, CodeImage)>,
}

impl AotBundle {
    pub fn image_index(&mut self) -> FxHashMap<u64, CodeImage> {
        std::mem::take(&mut self.images).into_iter().collect()
    }
}

pub trait Carrier: Sync {
    fn read(&self, identity: Identity) -> Result<Option<AotBundle>, String>;

    fn attach(
        &self,
        identity: Identity,
        runtime: &Path,
        out: &Path,
        bundle: &AotBundle,
    ) -> Result<(), String>;
}

pub struct AppendedTrailer;

pub static APPENDED_TRAILER: AppendedTrailer = AppendedTrailer;

impl Carrier for AppendedTrailer {
    fn read(&self, identity: Identity) -> Result<Option<AotBundle>, String> {
        read_trailer_of_running_image(identity)
    }

    fn attach(
        &self,
        identity: Identity,
        runtime: &Path,
        out: &Path,
        bundle: &AotBundle,
    ) -> Result<(), String> {
        append_trailer(identity, runtime, out, bundle)
    }
}

fn read_trailer_of_running_image(identity: Identity) -> Result<Option<AotBundle>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut file = std::fs::File::open(&exe).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    if len < TRAILER_LEN {
        return Ok(None);
    }
    let mut trailer = [0u8; TRAILER_LEN as usize];
    file.seek(SeekFrom::End(-(TRAILER_LEN as i64)))
        .and_then(|_| file.read_exact(&mut trailer))
        .map_err(|e| e.to_string())?;
    if &trailer[8..12] != MAGIC_VEXE {
        return Ok(None);
    }
    let payload_len = u64::from_le_bytes(trailer[0..8].try_into().map_err(|_| "trailer")?);
    let announced = payload_len
        .checked_add(TRAILER_LEN)
        .filter(|announced| *announced <= len)
        .ok_or_else(|| "the trailer announces more bytes than the file has".to_owned())?;
    let mut envelope = vec![0u8; payload_len as usize];
    file.seek(SeekFrom::Start(len - announced))
        .and_then(|_| file.read_exact(&mut envelope))
        .map_err(|e| e.to_string())?;
    let payload =
        read_artifact(identity, ArtifactKind::AotBundle, &envelope).map_err(|e| e.to_string())?;
    postcard::from_bytes(payload)
        .map(Some)
        .map_err(|e| e.to_string())
}

fn append_trailer(
    identity: Identity,
    stub: &Path,
    out: &Path,
    bundle: &AotBundle,
) -> Result<(), String> {
    let payload = postcard::to_allocvec(bundle).map_err(|e| e.to_string())?;
    let envelope = write_artifact(
        identity,
        ArtifactKind::AotBundle,
        ArtifactClass::Portable,
        &payload,
    );
    let mut bytes =
        std::fs::read(stub).map_err(|e| format!("cannot read '{}': {e}", stub.display()))?;
    bytes.extend_from_slice(&envelope);
    bytes.extend_from_slice(&(envelope.len() as u64).to_le_bytes());
    bytes.extend_from_slice(MAGIC_VEXE);
    std::fs::write(out, bytes).map_err(|e| format!("cannot write '{}': {e}", out.display()))?;
    make_executable(out)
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
