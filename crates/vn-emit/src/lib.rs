mod body;
mod class_members;
mod classes;
mod decl_classify;
mod decorators;
mod enum_links;
mod enum_sigs;
mod enums;
mod extensions;
mod free_functions;
mod functions;
mod imports_exports;
mod module_globals;
mod module_locals;
mod module_top;
mod namespace_scope;
mod namespaces;
mod nested_types;
mod prelude;
mod struct_links;
mod tables;
mod ty;
mod wildcard;

pub use ty::{lower_type, NameResolver, NoNames};

use body::ModuleCtx;
use extensions::emit_extensions;
use imports_exports::{collect_exports, collect_imports, math_intrinsic_imports, native_targets};
use rustc_hash::FxHashMap;
use std::sync::Arc;
use vn_core::ast::{AstArena, AstId, Program};
use vn_sem::bind::BindResult;
use vn_sem::output::TypeEntry;
use vn_tir::{BackendTy, SigId, TirFunction, TirModule, TyTable};

pub fn emit_module(
    library: &vn_modules::library::Library,
    program: &Program,
    ast_arena: &AstArena,
    bind: &BindResult,
    expr_table: &FxHashMap<AstId, TypeEntry>,
    call_mappings: &FxHashMap<AstId, Vec<Option<usize>>>,
    desugar: &vn_sem::output::Desugarings,
) -> TirModule {
    let interner = &bind.interner;
    let mut types = TyTable::default();
    ty::prime(&mut types);

    let tables::Tables {
        classes,
        class_origins,
        enums,
        names,
    } = tables::build(bind, desugar, &mut types);

    let mut declared = module_globals::collect_declared(program, ast_arena, interner, bind);
    let prelude = prelude::prelude_imports(
        library,
        &program.filename,
        &declared,
        bind,
        ast_arena,
        interner,
    );
    let mut linked_extensions = extensions::extension_imports(bind, desugar, &declared);
    let wildcard = wildcard::wildcard_members(bind, ast_arena, interner);
    linked_extensions.extend(wildcard.imports);
    for import in prelude.iter().chain(&linked_extensions) {
        declared.extend(import.specs.iter().map(|spec| spec.local.clone()));
    }

    let mut member_types = namespace_scope::imported_globals(&bind.namespace_imports);
    member_types.extend(wildcard.types);
    declared.extend(member_types.iter().map(|(name, _)| name.clone()));
    for namespace in &bind.namespace_imports {
        if namespace.binding == namespace.hang {
            declared.remove(&namespace.hang);
        }
    }
    let symbol_types: rustc_hash::FxHashMap<u32, vn_sem::types::Type> = bind
        .arena
        .all()
        .iter()
        .filter_map(|symbol| symbol.ty.map(|ty| (symbol.offset, ty)))
        .collect();
    member_types.extend(
        namespaces::member_declarations(program, ast_arena, interner)
            .into_iter()
            .map(|(name, offset)| (name, symbol_types.get(&offset).copied())),
    );

    let module_globals::GlobalSlots {
        slots: global_slots,
        globals,
        names: global_names,
        nested,
        first_nested_ordinal,
        enum_objects,
    } = module_globals::assign_global_slots(
        program,
        ast_arena,
        bind,
        &mut types,
        &names,
        &declared,
        &enums,
        &member_types,
        &wildcard.type_objects,
    );

    let core_ops = module_globals::core_method_ops(library, bind);
    let core_static_ops = module_globals::core_static_ops(library, bind);
    let math_intrinsics = math_intrinsic_imports(program, ast_arena, interner, bind);
    let native_targets = native_targets(library, program, ast_arena, interner, bind);

    let free_functions::FreeFunctions {
        list: free_fns,
        index: fn_index,
        scoped: scoped_fns,
        scoped_direct,
        decorated: decorated_fns,
        typed: typed_fns,
    } = free_functions::collect_free_functions(program, ast_arena, interner);

    let (mut namespace_scope, namespace_exports) =
        namespace_scope::declared_scope(program, ast_arena, interner);
    namespace_scope::add_imported_paths(&bind.namespace_imports, &mut namespace_scope);

    let source_dir = module_dir(program.filename.as_ref());
    let constructed = std::cell::RefCell::new(std::collections::BTreeSet::new());
    let built_enums = std::cell::RefCell::new(std::collections::BTreeSet::new());
    let ctx = ModuleCtx {
        constructed: &constructed,
        built_enums: &built_enums,
        names: &names,
        classes: &classes,
        enums: &enums,
        globals: &global_slots,
        enum_objects: &enum_objects,
        fns: &fn_index,
        scoped_fns: &scoped_direct,
        namespaces: &namespace_scope,
        decorated_fns: &decorated_fns,
        typed_fns: &typed_fns,
        call_mappings,
        desugar,
        core_ops: &core_ops,
        core_static_ops: &core_static_ops,
        math_intrinsics: &math_intrinsics,
        native_targets: &native_targets,
        interner,
        checker_table: &bind.ty_table,
        annotation_types: &bind.annotation_types,
        type_names: &bind.declared_type_names,
        nested_types: &nested,
        declared_types: &symbol_types,
        source_dir: &source_dir,
    };

    let n_free = free_fns.len() as u32;
    let mut functions: Vec<TirFunction> = Vec::new();
    let mut closures: Vec<TirFunction> = Vec::new();

    for (f, ns) in &free_fns {
        let tf = functions::emit_function(
            f,
            ns.as_deref(),
            ast_arena,
            expr_table,
            &mut types,
            &ctx,
            &mut closures,
            n_free,
        );
        functions.push(tf);
    }

    let tl_base = n_free;
    let ((top_locals, top_bindings), top_has_await, top_body) = module_top::lower_top_level(
        program,
        ast_arena,
        &ctx,
        &scoped_fns,
        &global_slots,
        interner,
        &mut types,
        expr_table,
        &mut closures,
        tl_base,
    );
    let top_level = TirFunction {
        name: Arc::from("<module>"),
        sig: SigId(0),
        params: vec![],
        return_ty: BackendTy::Void,
        locals: top_locals,
        bindings: top_bindings,
        body: top_body,
        has_this: false,
        this_class: None,
        is_async: top_has_await,
        is_generator: false,
        has_rest: false,
        force_inline: false,
        type_args_param: None,
        type_captures: Vec::new(),
        type_scopes: Vec::new(),
    };

    functions.extend(closures);

    let class_defs = classes::build_class_defs(
        program,
        ast_arena,
        bind,
        &ctx,
        expr_table,
        &mut types,
        &mut functions,
        &nested,
        first_nested_ordinal,
    );

    emit_extensions(
        program,
        ast_arena,
        &ctx,
        expr_table,
        &mut types,
        &mut functions,
    );

    let mut imports = prelude;
    imports.extend(collect_imports(program, ast_arena, interner));
    namespace_scope::import_members(&mut imports, &bind.namespace_imports);
    imports.extend(linked_extensions);
    for import in imports.iter_mut() {
        let binds_values = !import.is_type_only;
        for spec in import.specs.iter_mut() {
            let binds_enum = match spec.kind {
                vn_tir::TirImportKind::Named(_) => binds_values,
                vn_tir::TirImportKind::Namespace => false,
            };
            if binds_enum {
                spec.variants = module_globals::imported_variants(
                    &enums,
                    &global_slots,
                    &enum_objects,
                    &spec.local,
                );
            }
        }
    }
    let mut exports = collect_exports(program, ast_arena, interner, &namespace_exports);
    exports.extend(
        extensions::exported_extension_names(program, ast_arena, bind)
            .into_iter()
            .map(|name| vn_tir::TirExport {
                exported: name.clone(),
                local: name,
                reexport_from: None,
                namespace: false,
            }),
    );

    let mut module = TirModule {
        source_file: Arc::from(program.filename.as_ref()),
        imports,
        exports,
        types,
        classes,
        class_origins,
        enums,
        functions,
        globals,
        global_names,
        rebound_globals: Default::default(),
        class_defs,
        top_level,
        enum_fast_paths: Default::default(),
    };
    struct_links::export_declared(&mut module);
    struct_links::link_constructed(&mut module, constructed.into_inner(), &declared);
    enum_links::link_built(&mut module, built_enums.into_inner());
    module_locals::promote(&mut module, program, ast_arena, interner);
    module.rebound_globals = Arc::new(vn_tir::globals::rebound_globals(&module));
    module
}

fn module_dir(filename: &str) -> Arc<str> {
    let normalized = vn_core::paths::portable_path(filename);
    match normalized.rfind('/') {
        Some(at) => Arc::from(&normalized[..at]),
        None => Arc::from("."),
    }
}
