use super::classes::top_level_type_builds;
use super::decl_classify::{declares_type_object, is_type_symbol, is_value_symbol};
use super::extensions::collect_extension_names;
use super::namespaces::collect_decl_names;
use super::nested_types::NestedTypes;
use super::tables::NameIndex;
use super::ty::lower_type;
use crate::NameResolver;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use vn_core::ast::{AstArena, MetaProperty, Pattern, Program, StmtKind};
use vn_core::AtomInterner;
use vn_sem::bind::BindResult;
use vn_tir::{BackendTy, EnumId, EnumInfo, TyTable};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoreStaticKind {
    Method,
    Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CoreStatic {
    pub(crate) op: u64,
    pub(crate) kind: CoreStaticKind,
}

fn lower_global(
    name: &Arc<str>,
    ty: &vn_sem::types::Type,
    table: &vn_sem::types::CheckerTyTable,
    interner: &vn_core::AtomInterner,
    types: &mut TyTable,
    names: &dyn crate::ty::NameResolver,
) -> BackendTy {
    let generics = if let vn_core::TypeKind::Fn(function) = table.get(ty.0) {
        table.get_function(function).type_params.clone()
    } else {
        Vec::new()
    };
    types.open_params(vn_tir::ParamOwner::Function(name.clone()), generics);
    let lowered = lower_type(ty, table, interner, types, names);
    types.close_params();
    lowered
}

pub(super) fn core_static_ops(
    library: &vn_modules::library::Library,
    bind: &BindResult,
) -> FxHashMap<(Arc<str>, Arc<str>), CoreStatic> {
    let mut out = FxHashMap::default();
    let Some(core) = bind.core.as_ref() else {
        return out;
    };
    for cname in vn_core::op_id::core_class_names() {
        let Some(info) = core.types.classes.get(cname) else {
            continue;
        };
        for m in &info.members {
            use vn_sem::types::ClassMemberKind as K;
            if !m.is_static || m.is_async || m.is_generator {
                continue;
            }
            let kind = match m.kind {
                K::Method => CoreStaticKind::Method,
                K::Property => CoreStaticKind::Value,
                K::Constructor | K::Function | K::Variable | K::Getter | K::Setter | K::Type(_) => {
                    continue
                }
            };
            if let Some(op) = library.native_op_id(vn_core::op_id::CORE_MODULE, cname, &m.name) {
                out.insert((Arc::from(cname), m.name.clone()), CoreStatic { op, kind });
            }
        }
    }
    out
}

pub(super) fn core_method_ops(
    library: &vn_modules::library::Library,
    bind: &BindResult,
) -> FxHashMap<(Arc<str>, Arc<str>), u64> {
    let mut out = FxHashMap::default();
    let Some(core) = bind.core.as_ref() else {
        return out;
    };
    for cname in vn_core::op_id::core_class_names() {
        let Some(info) = core.types.classes.get(cname) else {
            continue;
        };
        for m in &info.members {
            if m.is_static || m.is_async || m.is_generator {
                continue;
            }
            let key: Arc<str> = match (m.kind, m.is_readonly) {
                (vn_sem::types::ClassMemberKind::Method, _) => m.name.clone(),
                (vn_sem::types::ClassMemberKind::Getter, _)
                | (vn_sem::types::ClassMemberKind::Property, true) => {
                    Arc::from(vn_core::AccessorKind::Get.key(&m.name))
                }
                (
                    vn_sem::types::ClassMemberKind::Property
                    | vn_sem::types::ClassMemberKind::Function
                    | vn_sem::types::ClassMemberKind::Variable
                    | vn_sem::types::ClassMemberKind::Constructor
                    | vn_sem::types::ClassMemberKind::Setter
                    | vn_sem::types::ClassMemberKind::Type(_),
                    _,
                ) => continue,
            };
            if let Some(id) = library.native_op_id(vn_core::op_id::CORE_MODULE, cname, &m.name) {
                out.insert((Arc::from(cname), key), id);
            }
        }
    }
    out
}

pub(super) fn collect_declared(
    program: &Program,
    ast_arena: &AstArena,
    interner: &AtomInterner,
    bind: &BindResult,
) -> FxHashSet<Arc<str>> {
    let mut declared: FxHashSet<Arc<str>> = FxHashSet::default();
    for &stmt in &program.body {
        let kind = &ast_arena.stmt(stmt).kind;
        if let StmtKind::Decl(d) = kind {
            collect_decl_names(d, &mut declared, interner);
        }
        if let StmtKind::Using { declarations, .. } = kind {
            for d in declarations {
                if let Pattern::Identifier { name, .. } = &d.id {
                    declared.insert(Arc::from(interner.resolve(*name)));
                }
            }
        }
    }
    collect_extension_names(
        program,
        ast_arena,
        &mut declared,
        interner,
        &bind.annotation_types,
        &bind.ty_table,
    );
    declared
}

pub(super) struct GlobalSlots {
    pub(super) slots: FxHashMap<Arc<str>, u32>,
    pub(super) globals: Vec<BackendTy>,
    pub(super) names: Vec<Arc<str>>,
    pub(super) nested: NestedTypes,
    pub(super) first_nested_ordinal: u32,
    pub(super) enum_objects: FxHashMap<u32, EnumId>,
}

pub(super) fn variant_binding(
    types: &mut TyTable,
    enum_id: EnumId,
    variant: &vn_tir::VariantInfo,
) -> (Arc<str>, BackendTy) {
    let built = BackendTy::enumeration(enum_id);
    let held = if variant.payload.is_empty() {
        built
    } else {
        BackendTy::Fn(types.intern_signature(vn_tir::Signature {
            params: variant.payload.clone(),
            return_ty: built,
            has_rest: false,
        }))
    };
    (vn_tir::variant_global(enum_id, &variant.name), held)
}

pub(super) fn imported_variants(
    enums: &[EnumInfo],
    slots: &FxHashMap<Arc<str>, u32>,
    enum_objects: &FxHashMap<u32, EnumId>,
    local: &str,
) -> Vec<vn_tir::TirImportedVariant> {
    let Some((enum_id, info)) = slots
        .get(local)
        .and_then(|slot| enum_objects.get(slot))
        .and_then(|id| Some((*id, enums.get(id.0 as usize)?)))
    else {
        return Vec::new();
    };
    info.variants
        .iter()
        .enumerate()
        .filter_map(|(slot, variant)| {
            let global = slots.get(&vn_tir::variant_global(enum_id, &variant.name))?;
            Some(vn_tir::TirImportedVariant {
                slot: u16::try_from(slot).ok()?,
                global: *global,
            })
        })
        .collect()
}

fn declared_type(names: &NameIndex, name: &str) -> Option<BackendTy> {
    names
        .class_id(name)
        .map(BackendTy::class)
        .or_else(|| names.enum_id(name).map(BackendTy::enumeration))
}

pub(super) fn assign_global_slots(
    program: &Program,
    ast_arena: &AstArena,
    bind: &BindResult,
    types: &mut TyTable,
    names: &NameIndex,
    declared: &FxHashSet<Arc<str>>,
    enums: &[EnumInfo],
    member_types_in: &[(Arc<str>, Option<vn_sem::types::Type>)],
    type_objects: &FxHashSet<Arc<str>>,
) -> GlobalSlots {
    let interner = &bind.interner;
    let mut global_slots: FxHashMap<Arc<str>, u32> = FxHashMap::default();
    let mut globals: Vec<BackendTy> = Vec::new();
    for property in MetaProperty::ALL {
        let Some(slot) = property.global_slot() else {
            continue;
        };
        debug_assert_eq!(slot as usize, globals.len());
        globals.push(crate::ty::lower_primitive(property.value_type()));
        global_slots.insert(Arc::from(property.source_text()), slot);
    }
    for sym in bind.global_symbols() {
        if !is_value_symbol(sym.kind) {
            continue;
        }
        let sym_name: Arc<str> = Arc::from(interner.resolve(sym.name));
        if !declared.contains(&sym_name) {
            continue;
        }
        if global_slots.contains_key(&sym_name) {
            continue;
        }
        let slot = globals.len() as u32;
        let lowered = sym
            .ty
            .as_ref()
            .map(|t| lower_global(&sym_name, t, &bind.ty_table, interner, types, names))
            .unwrap_or_else(|| unreachable!("the binder types every module global"));
        globals.push(if declares_type_object(sym.kind) {
            BackendTy::ClassObject(types.intern(lowered))
        } else {
            lowered
        });
        global_slots.insert(sym_name, slot);
    }
    {
        let type_names: FxHashSet<Arc<str>> = bind
            .global_symbols()
            .filter(|symbol| is_type_symbol(symbol.kind))
            .map(|symbol| Arc::from(interner.resolve(symbol.name)))
            .collect();
        let mut extra: Vec<Arc<str>> = declared
            .iter()
            .filter(|n| !global_slots.contains_key(n.as_ref()) && !type_names.contains(n.as_ref()))
            .cloned()
            .collect();
        extra.sort();
        let member_types: FxHashMap<&str, vn_sem::types::Type> = member_types_in
            .iter()
            .filter_map(|(name, ty)| Some((name.as_ref(), (*ty)?)))
            .collect();
        for name in extra {
            let slot = globals.len() as u32;
            let held = match declared_type(names, &name) {
                Some(declared) => BackendTy::ClassObject(types.intern(declared)),
                None => {
                    let lowered = member_types
                        .get(name.as_ref())
                        .map(|ty| lower_global(&name, ty, &bind.ty_table, interner, types, names))
                        .unwrap_or_else(|| unreachable!("the binder types every module global"));
                    let own_name = |path: &str| path.rsplit("::").next().map(str::to_owned);
                    let names_itself = if let BackendTy::Enum(id, _) = lowered {
                        enums
                            .get(id.0 as usize)
                            .is_some_and(|info| own_name(&info.name) == own_name(&name))
                    } else {
                        false
                    };
                    if names_itself || type_objects.contains(&name) {
                        BackendTy::ClassObject(types.intern(lowered))
                    } else {
                        lowered
                    }
                }
            };
            globals.push(held);
            global_slots.insert(name, slot);
        }
    }
    let top_types = super::nested_types::top_level_types(
        program,
        ast_arena,
        interner,
        &bind.declared_type_names,
    );
    let first_nested_ordinal = top_level_type_builds(program, ast_arena);
    let nested = NestedTypes::collect(
        bind,
        &top_types,
        &global_slots,
        globals.len() as u32,
        first_nested_ordinal,
    );
    for (name, slot) in nested.new_globals(&global_slots) {
        debug_assert_eq!(slot as usize, globals.len());
        let declared = declared_type(names, &name)
            .unwrap_or_else(|| unreachable!("the binder types every module global"));
        globals.push(BackendTy::ClassObject(types.intern(declared)));
        global_slots.insert(name, slot);
    }
    let mut enum_objects: FxHashMap<u32, EnumId> = FxHashMap::default();
    for (slot, held) in globals.iter().enumerate() {
        if let BackendTy::ClassObject(instance) = held
            && let BackendTy::Enum(id, _) = types.get(*instance)
        {
            enum_objects.insert(slot as u32, id);
        }
    }
    let mut reachable: Vec<EnumId> = enum_objects.values().copied().collect();
    reachable.sort_by_key(|id| id.0);
    reachable.dedup();
    for enum_id in reachable {
        let id = enum_id.0 as usize;
        let Some(info) = enums.get(id) else {
            continue;
        };
        for variant in &info.variants {
            let (global, held) = variant_binding(types, enum_id, variant);
            global_slots.insert(global, globals.len() as u32);
            globals.push(held);
        }
    }
    let mut global_names: Vec<Arc<str>> = vec![Arc::from(""); globals.len()];
    for (name, &slot) in &global_slots {
        global_names[slot as usize] = name.clone();
    }
    GlobalSlots {
        slots: global_slots,
        globals,
        names: global_names,
        nested,
        first_nested_ordinal,
        enum_objects,
    }
}
