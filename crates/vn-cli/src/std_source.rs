use std::path::Path;

use vn_builtins::StdInput;
use vn_modules::artifact::ArtifactKind;
use vn_modules::std_image::StdImage;
use vn_modules::std_root::{self, StdProvenance, StdSource};
use vn_modules::store::{Area, ArtifactStore};

const IMAGE_BUILD_COMMAND: &str = "std-bundle";

pub fn register() {
    let building_image = std::env::args().nth(1).as_deref() == Some(IMAGE_BUILD_COMMAND);
    if let Some(input) = select(building_image) {
        vn_builtins::register_std(input);
    }
}

fn select(building_image: bool) -> Option<StdInput> {
    let (source, provenance) = std_root::resolve();
    Some(match source {
        StdSource::Embedded => match carried_image() {
            Some(bytes) => match StdImage::parse(vn_toolchain::TOOLCHAIN.frontend, bytes) {
                Ok(image) => StdInput::Image {
                    image,
                    tree_root: None,
                    provenance,
                },
                Err(reason) => StdInput::Unavailable(format!("stdlib image corrupt: {reason}")),
            },
            None if provenance == StdProvenance::Env => StdInput::Unavailable(format!(
                "{}={} was requested but this binary has no stdlib compiled into it",
                vn_core::env::EnvVar::Std.name(),
                std_root::STD_EMBEDDED_SENTINEL
            )),
            None => return None,
        },
        StdSource::SourceTree(root) if building_image => StdInput::Tree { root, provenance },
        StdSource::SourceTree(root) => match image_for_tree(&root) {
            Ok(image) => StdInput::Image {
                image,
                tree_root: Some(root),
                provenance,
            },
            Err(reason) => StdInput::Unavailable(reason),
        },
    })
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
    let key = crate::std_stamp::tree_stamp(root, &store);
    let path = store.entry_path(ArtifactKind::StdBundle, key);
    if let Ok(image) = read_image(&path) {
        vn_modules::store::mark_used(&path);
        return Ok(image);
    }
    let staged = store
        .stage(ArtifactKind::StdBundle, key)
        .map_err(|e| format!("cannot prepare the std image cache: {e}"))?;
    build_image(root, &staged)?;
    store
        .commit(&staged, ArtifactKind::StdBundle, key)
        .map_err(|e| format!("cannot store the std image at {}: {e}", path.display()))?;
    read_image(&path)
}

fn read_image(path: &Path) -> Result<StdImage, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("cannot read the std image {}: {e}", path.display()))?;
    StdImage::parse(
        vn_toolchain::TOOLCHAIN.frontend,
        Box::leak(bytes.into_boxed_slice()),
    )
}

fn build_image(root: &Path, out: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot locate vn: {e}"))?;
    let output = std::process::Command::new(exe)
        .arg(IMAGE_BUILD_COMMAND)
        .arg("--std-dir")
        .arg(root)
        .arg("--out")
        .arg(out)
        .env(vn_core::env::EnvVar::Std.name(), root)
        .output()
        .map_err(|e| format!("cannot run vn {IMAGE_BUILD_COMMAND}: {e}"))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(out);
        return Err(format!(
            "cannot build the std image from {}:\n{}",
            root.display(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}
