use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::artifact::Toolchain;
use crate::layer::Layer;
use crate::spec::{ModuleKind, ModuleSpec};
use crate::std_image::StdImage;
use crate::std_root::{SourceModule, StdProvenance};

const NATIVE_CONTRACT_CRATE_PREFIX: &str = "vn-native-";

#[derive(Clone)]
pub struct Distribution {
    pub toolchain: Toolchain,
    pub library: Arc<Library>,
}

#[derive(Clone, Copy)]
pub struct NativeCatalog {
    pub specs: &'static [ModuleSpec],
    pub op_id: fn(&str, &str, &str) -> Option<u64>,
    pub op_module: fn(u64) -> Option<&'static str>,
}

#[derive(Clone, Copy)]
pub struct ProvidedModule {
    pub source: &'static str,
    pub interface: Option<&'static [u8]>,
    pub bytecode: Option<&'static [u8]>,
    pub templates: Option<&'static [u8]>,
}

enum StdContent {
    Absent,
    Broken(String),
    Image(StdImage),
    Sources,
}

pub struct Library {
    natives: NativeCatalog,
    content: StdContent,
    specs: Vec<ModuleSpec>,
    tree: Option<Tree>,
    provenance: Option<StdProvenance>,
}

struct Tree {
    root: PathBuf,
    canonical_root: PathBuf,
}

impl Tree {
    fn at(root: PathBuf) -> Self {
        let canonical_root = std::fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        Self {
            root,
            canonical_root,
        }
    }
}

impl Library {
    pub fn without_std(natives: NativeCatalog) -> Self {
        Self {
            natives,
            content: StdContent::Absent,
            specs: combine(natives.specs, Vec::new()),
            tree: None,
            provenance: None,
        }
    }

    pub fn broken(natives: NativeCatalog, reason: String) -> Self {
        Self {
            content: StdContent::Broken(reason),
            ..Self::without_std(natives)
        }
    }

    pub fn from_image(
        natives: NativeCatalog,
        image: StdImage,
        tree_root: Option<PathBuf>,
        provenance: StdProvenance,
    ) -> Self {
        if image.host_api_version != vn_core::HOST_API_VERSION {
            return Self::broken(
                natives,
                format!(
                    "stdlib image incompatible: it requires host API v{} but this vn provides v{}",
                    image.host_api_version,
                    vn_core::HOST_API_VERSION
                ),
            );
        }
        let std_specs = image
            .headers()
            .filter(|m| ModuleKind::Stdlib.owns(m.id))
            .map(|m| ModuleSpec::stdlib(m.id, m.path, m.pure))
            .collect();
        Self {
            specs: combine(natives.specs, std_specs),
            natives,
            content: StdContent::Image(image),
            tree: tree_root.map(Tree::at),
            provenance: Some(provenance),
        }
    }

    pub fn from_sources(
        natives: NativeCatalog,
        root: PathBuf,
        modules: &[SourceModule],
        provenance: StdProvenance,
    ) -> Self {
        let std_specs = modules
            .iter()
            .map(|m| {
                ModuleSpec::stdlib(
                    Box::leak(m.id.clone().into_boxed_str()),
                    Box::leak(m.path.clone().into_boxed_str()),
                    false,
                )
            })
            .collect();
        Self {
            specs: combine(natives.specs, std_specs),
            natives,
            content: StdContent::Sources,
            tree: Some(Tree::at(root)),
            provenance: Some(provenance),
        }
    }

    pub fn load_error(&self) -> Option<&str> {
        match &self.content {
            StdContent::Broken(reason) => Some(reason),
            StdContent::Absent | StdContent::Image(_) | StdContent::Sources => None,
        }
    }

    pub fn description(&self) -> Option<(String, StdProvenance)> {
        let provenance = self.provenance?;
        let text = match &self.content {
            StdContent::Image(image) => format!("stdlib image v{}", image.std_version),
            StdContent::Sources => format!("source tree {}", self.tree_root()?.display()),
            StdContent::Absent | StdContent::Broken(_) => return None,
        };
        Some((text, provenance))
    }

    pub fn tree_root(&self) -> Option<&Path> {
        self.tree.as_ref().map(|tree| tree.root.as_path())
    }

    pub fn image_envelope(&self) -> Option<Result<std::borrow::Cow<'static, [u8]>, String>> {
        match &self.content {
            StdContent::Image(image) => Some(image.envelope()),
            StdContent::Absent | StdContent::Broken(_) | StdContent::Sources => None,
        }
    }

    pub fn core_snapshot(&self) -> Option<&'static [u8]> {
        match &self.content {
            StdContent::Image(image) => image.core_snapshot(),
            StdContent::Absent | StdContent::Broken(_) | StdContent::Sources => None,
        }
    }

    pub fn image_identity(&self) -> u64 {
        match &self.content {
            StdContent::Image(image) => image.identity,
            StdContent::Absent | StdContent::Broken(_) | StdContent::Sources => 0,
        }
    }

    pub fn specs(&self) -> &[ModuleSpec] {
        &self.specs
    }

    pub fn spec_for(&self, specifier: &str) -> Option<ModuleSpec> {
        self.specs
            .binary_search_by(|spec| spec.id.cmp(specifier))
            .ok()
            .map(|at| self.specs[at])
    }

    pub fn is_known_module(&self, specifier: &str) -> bool {
        self.spec_for(specifier).is_some()
    }

    fn ids_of(&self, kind: ModuleKind) -> impl Iterator<Item = &'static str> + '_ {
        self.specs
            .iter()
            .filter(move |spec| spec.kind == kind)
            .map(|spec| spec.id)
    }

    pub fn core_module_ids(&self) -> Vec<&'static str> {
        self.ids_of(ModuleKind::Core).collect()
    }

    pub fn runtime_module_ids(&self) -> Vec<&'static str> {
        self.ids_of(ModuleKind::Runtime).collect()
    }

    pub fn std_module_ids(&self) -> Vec<&'static str> {
        self.ids_of(ModuleKind::Stdlib).collect()
    }

    pub fn prelude_modules(&self) -> impl Iterator<Item = &ModuleSpec> {
        self.specs
            .iter()
            .filter(|spec| spec.kind == ModuleKind::Core && spec.has_code)
    }

    pub fn is_prelude_module(&self, id: &str) -> bool {
        self.prelude_modules().any(|spec| spec.id == id)
    }

    pub fn module(&self, specifier: &str) -> Option<ProvidedModule> {
        if let StdContent::Image(image) = &self.content
            && let Some(module) = image.module(specifier)
        {
            return Some(ProvidedModule {
                source: module.source,
                interface: Some(module.interface).filter(|b| !b.is_empty()),
                bytecode: Some(module.bytecode),
                templates: Some(module.templates).filter(|b| !b.is_empty()),
            });
        }
        if ModuleKind::Stdlib.owns(specifier) {
            return None;
        }
        Some(ProvidedModule {
            source: self.spec_for(specifier)?.source()?,
            interface: None,
            bytecode: None,
            templates: None,
        })
    }

    pub fn source_path(&self, specifier: &str) -> Option<PathBuf> {
        let spec = self.spec_for(specifier)?;
        if spec.kind == ModuleKind::Stdlib {
            return Some(self.tree_root()?.join(spec.vn_source));
        }
        let path = PathBuf::from(spec.vn_source);
        path.exists().then_some(path)
    }

    pub fn native_op_id(&self, module: &str, namespace: &str, symbol: &str) -> Option<u64> {
        (self.natives.op_id)(module, namespace, symbol)
    }

    pub fn native_op_module(&self, op_id: u64) -> Option<&'static str> {
        (self.natives.op_module)(op_id)
    }

    pub fn layer_of_file(&self, file: &str) -> Layer {
        if ModuleKind::of(file).is_some() {
            return Layer::of_module(file);
        }
        let Some(tree) = &self.tree else {
            return Layer::User;
        };
        let path = std::fs::canonicalize(file).unwrap_or_else(|_| PathBuf::from(file));
        if path.starts_with(&tree.canonical_root) {
            Layer::Std
        } else if is_native_contract(&tree.canonical_root, &path) {
            Layer::Runtime
        } else {
            Layer::User
        }
    }
}

fn combine(natives: &[ModuleSpec], std_specs: Vec<ModuleSpec>) -> Vec<ModuleSpec> {
    let mut specs: Vec<ModuleSpec> = natives
        .iter()
        .filter(|native| !std_specs.iter().any(|spec| spec.id == native.id))
        .copied()
        .collect();
    specs.extend(std_specs);
    specs.sort_by(|a, b| a.id.cmp(b.id));
    specs
}

fn is_native_contract(std_root: &Path, file: &Path) -> bool {
    let Some(crates) = std_root.parent().map(|repo| repo.join("crates")) else {
        return false;
    };
    let Ok(inside) = file.strip_prefix(crates) else {
        return false;
    };
    let mut parts = inside
        .components()
        .map(|part| part.as_os_str().to_string_lossy());
    parts
        .next()
        .is_some_and(|name| name.starts_with(NATIVE_CONTRACT_CRATE_PREFIX))
        && parts.next().as_deref() == Some("src")
        && parts.next().as_deref() == Some("modules")
}
