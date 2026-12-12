use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use vn_jit_image::CodeImage;
use vn_modules::artifact::{read_artifact, write_artifact, ArtifactClass, ArtifactKind, Identity};
use vn_modules::attachment::Attachment;
use vn_types::capabilities::CapabilitySet;
use vn_types::FunctionProto;

#[derive(Serialize, Deserialize)]
pub struct AotBundle {
    pub entry: String,
    pub modules: BTreeMap<String, FunctionProto>,
    pub required_native_modules: Vec<String>,
    pub target: String,
    pub cpu: vn_core::cpu_level::CpuLevel,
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
    let Some(envelope) = Attachment::AotProgram.read(&exe)? else {
        return Ok(None);
    };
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
    Attachment::AotProgram.write(stub, out, &envelope)
}
