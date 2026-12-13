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
        self.check_enum_values(e);
        for member in &e.body {
            if let ClassMember::Property {
                key,
                key_range,
                modifiers,
                ..
            } = member
                && !modifiers.is_static
            {
                self.check_enum_intrinsic_clash(bind.interner.resolve(*key), *key_range);
            }
        }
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
                self.check_enum_intrinsic_clash(
                    bind.interner.resolve(field.name),
                    field.name_range,
                );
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

    fn check_enum_intrinsic_clash(&mut self, field: &str, range: vn_core::SourceRange) {
        use vn_core::MemberKey;
        let intrinsic = [MemberKey::Name, MemberKey::VariantName, MemberKey::RawValue]
            .into_iter()
            .any(|key| key.name() == field);
        if intrinsic {
            self.emit(
                Diagnostic::error(
                    ErrorCode::DuplicateMemberName,
                    format!(
                        "a field named '{field}' would hide the enum member of the same name: every enum value has `name`, `variantName` and `rawValue`, so the field needs another name"
                    ),
                )
                .with_range(range),
            );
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

    fn check_enum_values(&mut self, e: &EnumDecl) {
        use vn_core::ast::ExprKind;
        let arena = self.ast_arena;
        let mut ints: Vec<i128> = Vec::new();
        let mut strs: Vec<&str> = Vec::new();
        let mut previous_was_str = false;
        for variant in &e.members {
            let literal = variant.init.map(|init| (init, &arena.expr(init).kind));
            let (is_str, repeats) = match literal {
                Some((_, ExprKind::StrLiteral { value })) => {
                    let repeats = strs.contains(&value.as_str());
                    strs.push(value);
                    (Some(true), repeats)
                }
                Some((_, ExprKind::IntLiteral { value, .. })) => {
                    let repeats = ints.contains(value);
                    ints.push(*value);
                    (Some(false), repeats)
                }
                Some(_) | None => (None, false),
            };
            let message = match (is_str, repeats) {
                (Some(_), true) => Some("two members of an enum cannot share a value"),
                (Some(true), false) if !ints.is_empty() => {
                    Some("an enum has integer values or string values, not both")
                }
                (Some(false), false) if !strs.is_empty() => {
                    Some("an enum has integer values or string values, not both")
                }
                (None, _) if variant.init.is_none() && previous_was_str => Some(
                    "a member after a string value needs its own value: only integers count up",
                ),
                (Some(_) | None, _) => None,
            };
            if let Some(message) = message {
                self.emit(
                    vn_core::Diagnostic::error(vn_core::ErrorCode::InvalidEnumValue, message)
                        .with_range(variant.id_range),
                );
            }
            if let Some(kind) = is_str {
                previous_was_str = kind;
            }
        }
    }
}
