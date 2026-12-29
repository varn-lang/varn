use crate::module_globals::variant_binding;
use std::collections::BTreeSet;
use std::sync::Arc;
use vn_tir::{
    BackendTy, EnumId, TirImport, TirImportKind, TirImportSpec, TirImportedVariant, TirModule,
};

pub(super) fn link_built(module: &mut TirModule, built: BTreeSet<u32>) {
    for at in built {
        let id = EnumId(at);
        let Some(info) = module.enums.get(at as usize) else {
            continue;
        };
        let bound = info
            .variants
            .iter()
            .all(|v| (module.global_names).contains(&vn_tir::variant_global(id, &v.name)));
        let Some(source) = info.origin.clone().filter(|_| !bound) else {
            continue;
        };
        let name = info.name.clone();
        let local: Arc<str> = Arc::from(vn_core::linked_names::struct_link(&source, &name));
        let held = BackendTy::ClassObject(module.types.intern(BackendTy::enumeration(id)));
        module.globals.push(held);
        module.global_names.push(local.clone());
        let mut variants = Vec::with_capacity(info.variants.len());
        for (slot, variant) in (0u16..).zip(&info.variants) {
            variants.push(TirImportedVariant {
                slot,
                global: module.globals.len() as u32,
            });
            let (global, held) = variant_binding(&mut module.types, id, variant);
            module.globals.push(held);
            module.global_names.push(global);
        }
        module.imports.push(TirImport {
            source,
            is_type_only: false,
            specs: vec![TirImportSpec {
                local,
                kind: TirImportKind::Named(name),
                slot: None,
                variants,
            }],
        });
    }
}
