use vn_core::ast::{AstArena, Program};
use vn_core::AtomInterner;

pub fn verify_synthetic_imports(
    library: &vn_modules::library::Library,
    module_path: &str,
    program: &Program,
    ast_arena: &AstArena,
    interner: &AtomInterner,
    tir_sources: impl IntoIterator<Item = impl AsRef<str>>,
) -> Result<(), String> {
    let written = crate::stages::imports::collect_imports(program, ast_arena, interner);
    for src in tir_sources {
        let src = src.as_ref();
        if written.iter().any(|site| site.specifier == src) {
            continue;
        }
        if library.is_prelude_module(src) {
            continue;
        }
        return Err(format!(
            "E_LAYER: synthetic import '{src}' in '{module_path}' is not a prelude module"
        ));
    }
    Ok(())
}
