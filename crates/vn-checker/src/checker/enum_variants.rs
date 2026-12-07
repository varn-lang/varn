use super::recorder::Recorder;
use super::Checker;
use vn_core::ast::{ClassMember, EnumDecl, EnumMember, Param};
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;

impl Checker<'_> {
    pub(super) fn check_enum_variants(
        &mut self,
        rec: &mut Recorder,
        e: &EnumDecl,
        bind: &BindResult,
    ) {
        let constructor = e.body.iter().find_map(|member| match member {
            ClassMember::Constructor { params, .. } => Some(params.as_slice()),
            ClassMember::Method { .. }
            | ClassMember::Property { .. }
            | ClassMember::Field { .. }
            | ClassMember::Getter { .. }
            | ClassMember::Setter { .. } => None,
        });
        let mut declared: Vec<vn_core::Atom> = Vec::new();
        for variant in &e.members {
            if declared.contains(&variant.id) {
                self.emit(
                    vn_core::Diagnostic::error(
                        vn_core::ErrorCode::DuplicateMemberName,
                        format!(
                            "the enum already declares a variant named '{}'",
                            bind.interner.resolve(variant.id)
                        ),
                    )
                    .with_range(variant.id_range),
                );
            }
            declared.push(variant.id);
            for field in &variant.payload_fields {
                self.check_type_names(&field.ty, bind);
            }
            let values = variant
                .init
                .into_iter()
                .chain(variant.payload_fields.iter().filter_map(|field| field.init));
            for value in values {
                self.check_expr(rec, value, bind);
            }
            if let Some(params) = constructor {
                self.check_variant_arguments(rec, variant, params, bind);
            }
        }
    }

    fn check_variant_arguments(
        &mut self,
        rec: &mut Recorder,
        variant: &EnumMember,
        params: &[Param],
        bind: &BindResult,
    ) {
        let required = params
            .iter()
            .rposition(|p| p.default.is_none() && !p.is_optional && !p.is_rest)
            .map_or(0, |last| last + 1);
        let given = variant.args.len();
        if given < required || given > params.len() {
            let name = bind.interner.resolve(variant.id);
            self.emit(
                Diagnostic::error(
                    ErrorCode::TypeMismatch,
                    format!(
                        "variant '{name}' gives {given} argument(s) to a constructor that takes {}",
                        params.len()
                    ),
                )
                .with_range(variant.range),
            );
        }
        for (index, &argument) in variant.args.iter().enumerate() {
            let declared = params
                .get(index)
                .and_then(|p| p.type_ann.as_ref())
                .map(|ann| self.resolve_type_node_cached(ann, bind));
            self.with_expected(declared, |checker| {
                checker.check_expr(rec, argument, bind);
                let Some(declared) = declared else {
                    return;
                };
                let given = checker.infer_type(rec, argument, bind);
                if checker.value_fits(rec, &declared, &given, Some(argument), Some(bind)) {
                    return;
                }
                let declared = declared.display(&checker.ty_table, &bind.interner);
                let given = given.display(&checker.ty_table, &bind.interner);
                let range = checker.ast_arena.expr(argument).range;
                checker.emit(
                    Diagnostic::error(
                        ErrorCode::TypeMismatch,
                        format!("type mismatch: expected '{declared}', got '{given}'"),
                    )
                    .with_range(range),
                );
            });
        }
    }
}
