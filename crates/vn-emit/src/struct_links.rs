use rustc_hash::FxHashSet;
use std::collections::BTreeSet;
use std::sync::Arc;
use vn_tir::{BackendTy, ClassId, TirExport, TirImportKind, TirImportSpec, TirModule};

pub(super) fn export_declared(module: &mut TirModule) {
    let declared: Vec<Arc<str>> = module
        .classes
        .iter()
        .zip(&module.class_origins)
        .filter(|(class, origin)| {
            origin.is_none() && class.layout.is_value && module.global_names.contains(&class.name)
        })
        .map(|(class, _)| class.name.clone())
        .collect();
    module
        .exports
        .extend(declared.into_iter().map(|name| TirExport {
            exported: Arc::from(vn_core::linked_names::struct_export(&name)),
            local: name,
            reexport_from: None,
            namespace: false,
        }));
}

pub(super) fn link_constructed(
    module: &mut TirModule,
    constructed: BTreeSet<u32>,
    declared: &FxHashSet<Arc<str>>,
) {
    for at in constructed {
        let id = ClassId(at);
        let Some(source) = module.class_origins.get(at as usize).cloned().flatten() else {
            continue;
        };
        let Some(class) = module.classes.get_mut(at as usize) else {
            continue;
        };
        if class.import_binding.is_some() || declared.contains(&class.name) {
            continue;
        }
        let local: Arc<str> = Arc::from(vn_core::linked_names::struct_link(&source, &class.name));
        class.import_binding = Some(local.clone());
        let imported = Arc::from(vn_core::linked_names::struct_export(&class.name));
        let held = BackendTy::ClassObject(module.types.intern(BackendTy::Class(id)));
        module.globals.push(held);
        module.global_names.push(local.clone());
        module.imports.push(vn_tir::TirImport {
            source,
            is_type_only: false,
            specs: vec![TirImportSpec {
                local,
                kind: TirImportKind::Named(imported),
                slot: None,
                variants: Vec::new(),
            }],
        });
    }
}
