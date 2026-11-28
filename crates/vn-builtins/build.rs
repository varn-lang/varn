#![allow(clippy::disallowed_methods)]
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;

const NATIVE_CRATES: &[&str] = &[
    "vn-native-compress",
    "vn-native-ffi",
    "vn-native-gpu",
    "vn-native-sqlite",
    "vn-native-ui",
];

fn main() {
    println!("cargo:rerun-if-changed=src/modules");
    for extra in NATIVE_CRATES {
        println!("cargo:rerun-if-changed=../{extra}/src/modules");
    }

    let out_dir = std::env::var("OUT_DIR").unwrap();
    let out_path = Path::new(&out_dir).join("registry.generated.rs");
    let mut out = fs::File::create(&out_path).expect("failed to create registry.generated.rs");

    let mut keys: BTreeSet<(String, String, String)> = BTreeSet::new();
    writeln!(out, "pub static MODULE_REGISTRY: &[ModuleSpec] = &[").unwrap();
    for (layer, kind) in [
        ("core", "ModuleKind::Core"),
        ("runtime", "ModuleKind::Runtime"),
    ] {
        let root = Path::new("src/modules").join(layer);
        collect_modules(&root, &root, layer, kind, &mut out, &mut keys);
        for extra in NATIVE_CRATES {
            let root = Path::new("..").join(extra).join("src/modules").join(layer);
            if root.is_dir() {
                collect_modules(&root, &root, layer, kind, &mut out, &mut keys);
            }
        }
    }
    writeln!(out, "];").unwrap();
    emit_native_op_table(&keys);
}

fn native_module_id(layer: &str, rel: &str) -> String {
    match layer {
        "core" => vn_core::op_id::CORE_MODULE.to_string(),
        "runtime" => format!("runtime:{rel}"),
        other => panic!("`{other}` is not a module layer of src/modules"),
    }
}

fn record_keys(
    keys: &mut BTreeSet<(String, String, String)>,
    module: &str,
    contract: &vn_contract::ModuleContract,
) {
    for (namespace, symbol) in contract.native_keys() {
        let is_core_op = module == vn_core::op_id::CORE_MODULE
            && vn_core::op_id::KnownOp::from_names(&namespace, &symbol).is_some();
        if !is_core_op {
            keys.insert((module.to_string(), namespace, symbol));
        }
    }
}

fn emit_native_op_table(keys: &BTreeSet<(String, String, String)>) {
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let path = Path::new(&out_dir).join("native_ops.generated.rs");
    let mut out = fs::File::create(&path).expect("failed to create native_ops.generated.rs");
    writeln!(out, "pub static NATIVE_OP_KEYS: &[(&str, &str, &str)] = &[").unwrap();
    for (module, namespace, symbol) in keys {
        writeln!(out, "    ({module:?}, {namespace:?}, {symbol:?}),").unwrap();
    }
    writeln!(out, "];").unwrap();
}

fn collect_modules(
    root: &Path,
    dir: &Path,
    layer: &str,
    kind: &str,
    out: &mut impl Write,
    keys: &mut BTreeSet<(String, String, String)>,
) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()));
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();

    let contracts: Vec<&Path> = paths
        .iter()
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("vn"))
        .map(|p| p.as_path())
        .collect();
    let templates: Vec<&Path> = paths
        .iter()
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|e| e.to_str()) == Some(vn_contract::template::EXTENSION)
        })
        .map(|p| p.as_path())
        .collect();
    let rel = dir
        .strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    let native_module = native_module_id(layer, &rel);
    for template in templates {
        emit_template_entries(out, layer, kind, template, &native_module, keys);
    }
    match contracts.as_slice() {
        [] => {}
        [contract] => {
            assert!(
                !rel.is_empty(),
                "{} is a layer root, not a module",
                dir.display()
            );
            emit_spec_entry(
                out,
                &format!("{layer}:{rel}"),
                kind,
                contract,
                &native_module,
                keys,
            );
        }
        many => panic!(
            "{} holds {} .vn contracts; a module is exactly one",
            dir.display(),
            many.len()
        ),
    }

    for sub in paths.iter().filter(|p| p.is_dir()) {
        collect_modules(root, sub, layer, kind, out, keys);
    }
}

fn emit_template_entries(
    out: &mut impl Write,
    layer: &str,
    kind_expr: &str,
    template: &Path,
    native_module: &str,
    keys: &mut BTreeSet<(String, String, String)>,
) {
    let shown = template.to_string_lossy().replace('\\', "/");
    let label = label_of(&shown);
    let text = fs::read_to_string(template).unwrap_or_else(|e| panic!("cannot read {shown}: {e}"));
    let kinds = vn_contract::template::kinds(&text).unwrap_or_else(|e| panic!("{shown}: {e}"));
    for kind in kinds {
        let source = vn_contract::template::instantiate(&text, kind);
        let name = format!("{shown}#{}", kind.name());
        let surface =
            vn_contract::parse(&source, &name).unwrap_or_else(|e| panic!("template {name}: {e}"));
        record_keys(keys, native_module, &surface);
        let exports: String = surface
            .exports
            .iter()
            .map(|e| format!(r#""{e}","#))
            .collect();
        let code_exports: String = surface
            .code_exports
            .iter()
            .map(|e| format!(r#""{e}","#))
            .collect();
        let code = if surface.has_code { ".with_code()" } else { "" };
        writeln!(
            out,
            r#"    ModuleSpec::new("{layer}:types/{id}", {kind_expr}, "crates/{label}").with_source({source:?}).with_exports(&[{exports}]).with_code_exports(&[{code_exports}]){code},"#,
            id = kind.name(),
        )
        .unwrap();
    }
}

fn emit_spec_entry(
    out: &mut impl Write,
    id: &str,
    kind_expr: &str,
    contract: &Path,
    native_module: &str,
    keys: &mut BTreeSet<(String, String, String)>,
) {
    let include_path = contract.to_string_lossy().replace('\\', "/");
    let label = label_of(&include_path);
    let source =
        fs::read_to_string(contract).unwrap_or_else(|e| panic!("cannot read {include_path}: {e}"));
    let surface = vn_contract::parse(&source, &include_path)
        .unwrap_or_else(|e| panic!("contract {include_path}: {e}"));
    record_keys(keys, native_module, &surface);
    let exports: String = surface
        .exports
        .iter()
        .map(|e| format!(r#""{e}","#))
        .collect();
    let code_exports: String = surface
        .code_exports
        .iter()
        .map(|e| format!(r#""{e}","#))
        .collect();
    let code = if surface.has_code { ".with_code()" } else { "" };
    writeln!(
        out,
        r#"    ModuleSpec::new("{id}", {kind_expr}, "crates/{label}").with_source(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/{include_path}"))).with_exports(&[{exports}]).with_code_exports(&[{code_exports}]){code},"#,
    )
    .unwrap();
}

fn label_of(path: &str) -> String {
    match path.strip_prefix("../") {
        Some(rest) => rest.to_string(),
        None => format!("vn-builtins/{path}"),
    }
}
