pub(crate) mod completion;
mod decl_class;
mod decl_class_contracts;
mod decl_class_decorators;
mod decl_class_members;
mod decl_enum;
mod decl_fn;
mod decl_fn_builtins;
mod decl_misc;
mod decl_var;
mod decls;
pub(crate) mod decorator_purity;
pub(crate) mod decorator_receiver;
pub(crate) mod decorator_signature;
mod definite_assignment;
mod enum_variants;
mod equality;
pub(crate) mod foreign_classes;
pub(crate) mod foreign_collect;
mod foreign_enums;
mod generic_boundaries;
mod generic_uses;
mod literal_fit;
mod nominal_shapes;
mod param_defaults;
pub(crate) mod places;
mod positional_tuples;
mod predicate_return;
mod profile;
mod property_init;
pub(crate) mod recorder;
mod scope_records;
mod setup;
mod stages;
pub(crate) mod state;
mod stmts;
mod this_type;
mod type_names;
mod type_queries;

pub(crate) use state::{CursorState, GenericState, InferState, MemberState, NarrowState};

use vn_core::ast::AstArena;
use vn_core::ast::Program;
use vn_sem::output::{CheckOptions, CheckProfile, CheckResult};

pub(crate) use crate::checker_enrichment::enrich_call_returns;

pub struct Checker<'r> {
    pub(crate) resolver: &'r dyn vn_sem::resolver::ImportResolver,

    pub(crate) interrupt: vn_sem::output::Interrupt,

    pub(crate) ast_arena: &'r AstArena,
    pub(crate) diagnostics: vn_core::DiagnosticBag,
    pub(crate) source_file: std::sync::Arc<str>,
    pub(crate) narrow: NarrowState,
    pub(crate) infer: InferState,
    pub(crate) members: MemberState,
    pub(crate) generics: GenericState,
    pub(crate) cursor: CursorState,

    pub(crate) required_caps: std::collections::BTreeSet<String>,
    pub(crate) ty_table: std::sync::Arc<vn_sem::types::CheckerTyTable>,
}

impl<'r> Checker<'r> {
    pub fn check(
        program: &Program,
        ast_arena: &'r AstArena,
        interner: vn_core::AtomInterner,
        resolver: &'r dyn vn_sem::resolver::ImportResolver,
    ) -> CheckResult {
        Self::check_with(
            program,
            ast_arena,
            interner,
            resolver,
            CheckOptions::compile(),
        )
    }

    pub fn check_with(
        program: &Program,
        ast_arena: &'r AstArena,
        interner: vn_core::AtomInterner,
        resolver: &'r dyn vn_sem::resolver::ImportResolver,
        options: CheckOptions,
    ) -> CheckResult {
        Self::check_internal(program, ast_arena, interner, resolver, options)
    }

    fn check_internal(
        program: &Program,
        ast_arena: &'r AstArena,
        interner: vn_core::AtomInterner,
        resolver: &'r dyn vn_sem::resolver::ImportResolver,
        options: CheckOptions,
    ) -> CheckResult {
        let mut profile = CheckProfile::default();
        let (mut bind, source_file) =
            stages::prepare(program, ast_arena, interner, resolver, &mut profile);
        let mut checker = stages::init_checker(
            resolver,
            ast_arena,
            source_file.clone(),
            &bind,
            &mut profile,
        );
        let mut rec = recorder::Recorder::new(options.record_types);
        checker.interrupt = options.interrupt.clone();
        if !options.declarations_only {
            stages::run_pass(&mut checker, &mut rec, program, &mut bind, &mut profile);
        }
        stages::assemble(checker, rec, bind, ast_arena, source_file, &mut profile)
    }
}
