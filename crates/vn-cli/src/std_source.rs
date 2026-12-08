use std::path::{Path, PathBuf};

use vn_modules::artifact::ArtifactKind;
use vn_modules::library::{Library, NativeCatalog};
use vn_modules::project::Project;
use vn_modules::std_image::StdImage;
use vn_modules::std_root::{self, StdProvenance, StdRequest, StdSource};
use vn_modules::store::{Area, ArtifactStore};

pub fn load(flag: Option<&str>, project: &Project) -> Library {
    let natives = vn_builtins::natives();
    let request = StdRequest {
        flag,
        env: vn_core::env::process().std.as_deref(),
        manifest: std_root::manifest_tree(project),
    };
    match request.resolve() {
        Err(reason) => Library::broken(natives, reason),
        Ok((StdSource::SourceTree(root), provenance)) => from_tree(natives, root, provenance),
        Ok((StdSource::Embedded, provenance)) => match carried_image() {
            Some(bytes) => match StdImage::parse(vn_toolchain::TOOLCHAIN.frontend, bytes) {
                Ok(image) => Library::from_image(natives, image, None, provenance),
                Err(reason) => Library::broken(natives, format!("stdlib image corrupt: {reason}")),
            },
            None if provenance == StdProvenance::Embedded
                && Path::new(vn_toolchain::SOURCE_STD).is_dir() =>
            {
                from_tree(
                    natives,
                    vn_toolchain::SOURCE_STD.into(),
                    StdProvenance::BuildTree,
                )
            }
            None => Library::broken(
                natives,
                format!(
                    "this vn carries no standard library: pass --std <dir>, set {}, or declare \
                     `std = \"<dir>\"` in {}",
                    vn_core::env::EnvVar::Std.name(),
                    vn_modules::project::MANIFEST_FILE
                ),
            ),
        },
    }
}

fn from_tree(natives: NativeCatalog, root: PathBuf, provenance: StdProvenance) -> Library {
    match image_for_tree(&root) {
        Ok(image) => Library::from_image(natives, image, Some(root), provenance),
        Err(reason) => Library::broken(natives, reason),
    }
}

fn carried_image() -> Option<&'static [u8]> {
    #[cfg(feature = "embed-std")]
    {
        Some(include_bytes!("../../../dist/std.vna"))
    }
    #[cfg(not(feature = "embed-std"))]
    {
        let bytes = std::fs::read(vn_core::env::process().std_bundle.as_ref()?).ok()?;
        Some(Box::leak(bytes.into_boxed_slice()))
    }
}

fn image_for_tree(root: &Path) -> Result<StdImage, String> {
    let store = ArtifactStore::new(Area::Std, vn_toolchain::TOOLCHAIN.frontend);
    let key = crate::std_stamp::content_stamp(root, &store)
        .map_err(|e| format!("cannot read the std tree at {}: {e}", root.display()))?;
    let path = store.entry_path(ArtifactKind::StdBundle, key);
    if let Ok(image) = read_image(&path) {
        vn_modules::store::mark_used(&path);
        return Ok(image);
    }
    let previous = crate::std_stamp::last_image(root, &store)
        .and_then(|last| read_image(&store.entry_path(ArtifactKind::StdBundle, last)).ok());
    let bytes = vn_pipeline::stdlib_image::seal(
        vn_toolchain::TOOLCHAIN,
        vn_builtins::natives(),
        root,
        previous.as_ref(),
    )
    .map_err(|e| format!("cannot build the std image from {}:{e}", root.display()))?;
    let staged = store
        .stage(ArtifactKind::StdBundle, key)
        .map_err(|e| format!("cannot prepare the std image cache: {e}"))?;
    std::fs::write(&staged, &bytes)
        .and_then(|()| store.commit(&staged, ArtifactKind::StdBundle, key))
        .map_err(|e| format!("cannot store the std image at {}: {e}", path.display()))?;
    crate::std_stamp::remember_image(root, &store, key);
    parse_image(bytes)
}

fn read_image(path: &Path) -> Result<StdImage, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("cannot read the std image {}: {e}", path.display()))?;
    parse_image(bytes)
}

fn parse_image(bytes: Vec<u8>) -> Result<StdImage, String> {
    StdImage::parse(
        vn_toolchain::TOOLCHAIN.frontend,
        Box::leak(bytes.into_boxed_slice()),
    )
}
