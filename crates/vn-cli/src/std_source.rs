use std::path::{Path, PathBuf};

use vn_modules::artifact::ArtifactKind;
use vn_modules::attachment::Attachment;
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
        Ok((StdSource::Sealed, provenance)) => match sealed_image() {
            Err(reason) => Library::broken(
                natives,
                format!("the sealed standard library is damaged: {reason}"),
            ),
            Ok(Some(image)) => Library::from_image(natives, image, None, provenance),
            Ok(None)
                if provenance == StdProvenance::Sealed
                    && Path::new(vn_toolchain::SOURCE_STD).is_dir() =>
            {
                from_tree(
                    natives,
                    vn_toolchain::SOURCE_STD.into(),
                    StdProvenance::BuildTree,
                )
            }
            Ok(None) => Library::broken(
                natives,
                format!(
                    "this vn carries no standard library: pass --std <dir>, set {}, declare \
                     `std = \"<dir>\"` in {}, or seal it with `vn seal`",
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

fn sealed_image() -> Result<Option<StdImage>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Attachment::StdImage
        .region(&exe)?
        .map(|region| {
            StdImage::open_file(
                vn_toolchain::TOOLCHAIN.frontend,
                region.file,
                region.start,
                region.len,
            )
        })
        .transpose()
}

fn image_for_tree(root: &Path) -> Result<StdImage, String> {
    let store = ArtifactStore::new(Area::Std, vn_toolchain::TOOLCHAIN.frontend);
    let unreadable =
        |e: std::io::Error| format!("cannot read the std tree at {}: {e}", root.display());
    let modules = std_root::tree_modules(root);
    let stamp = crate::std_stamp::content_stamp(root, &modules, &store).map_err(unreadable)?;
    let key = stamp.content;
    let path = store.entry_path(ArtifactKind::StdImage, key);
    if let Ok(image) = read_image(&path) {
        vn_modules::store::mark_used(&path);
        return Ok(image);
    }
    let previous = crate::std_stamp::last_image(root, &store)
        .and_then(|last| read_image(&store.entry_path(ArtifactKind::StdImage, last)).ok());
    let sources = match stamp.sources {
        Some(sources) => sources,
        None => std_root::read_modules(root, &modules).map_err(unreadable)?,
    };
    let bytes = vn_pipeline::stdlib_image::seal(
        vn_toolchain::TOOLCHAIN,
        vn_builtins::natives(),
        root,
        sources,
        previous.as_ref(),
    )
    .map_err(|e| format!("cannot build the std image from {}:{e}", root.display()))?;
    let staged = store
        .stage(ArtifactKind::StdImage, key)
        .map_err(|e| format!("cannot prepare the std image cache: {e}"))?;
    std::fs::write(&staged, &bytes)
        .and_then(|()| store.commit(&staged, ArtifactKind::StdImage, key))
        .map_err(|e| format!("cannot store the std image at {}: {e}", path.display()))?;
    crate::std_stamp::remember_image(root, &store, key);
    parse_image(bytes)
}

fn read_image(path: &Path) -> Result<StdImage, String> {
    let unreadable =
        |e: std::io::Error| format!("cannot read the std image {}: {e}", path.display());
    let file = std::fs::File::open(path).map_err(unreadable)?;
    let len = file.metadata().map_err(unreadable)?.len();
    StdImage::open_file(vn_toolchain::TOOLCHAIN.frontend, file, 0, len)
}

fn parse_image(bytes: Vec<u8>) -> Result<StdImage, String> {
    StdImage::parse(
        vn_toolchain::TOOLCHAIN.frontend,
        Box::leak(bytes.into_boxed_slice()),
    )
}
