use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use crate::checker_expressions::name_suggestions::closest_in_list;
use vn_core::ast::{ExprId, ExprKind};
use vn_core::source::SourceRange;
use vn_core::{Diagnostic, ErrorCode, Suggestion, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::types::Type;

impl<'r> Checker<'r> {
    pub(super) fn check_member_expr(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        object: ExprId,
        property: ExprId,
        computed: bool,
        optional: bool,
        range: &SourceRange,
        bind: &BindResult,
    ) {
        let arena = self.ast_arena;
        let computed = computed && self.is_index_access(rec, expr, bind);
        let property_range = arena.expr(property).range;
        let called = std::mem::replace(&mut self.cursor.callee_position, false);
        if !called && !computed && matches!(arena.expr(object).kind, ExprKind::Super) {
            self.note_inherited_read(rec, property, bind);
        }
        if !computed || self.denotes_enum(rec, object, bind) {
            self.narrow.namespace_bases.insert(object);
        }
        if !computed
            && self.cursor.is_assignment_target
            && self.denotes_namespace(rec, object, bind)
        {
            self.emit(
                vn_core::Diagnostic::error(
                    vn_core::ErrorCode::NotAssignable,
                    "a namespace member cannot be assigned from outside: \
                     its exports are constant",
                )
                .with_range(*range),
            );
        }
        self.check_expr(rec, object, bind);
        self.narrow.namespace_bases.remove(&object);
        if computed {
            let indexed_ty = self.infer_type(rec, object, bind);
            if self.reject_unknown_operand(&indexed_ty, "index", *range) {
                self.check_expr(rec, property, bind);
                return;
            }
            if !optional && indexed_ty.is_nullable(&self.ty_table) {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::PossibleNullDereference,
                        format!(
                            "object is possibly null: cannot index nullable type '{}'",
                            indexed_ty.display(&self.ty_table, &bind.interner)
                        ),
                    )
                    .with_suggestion(Suggestion::new(
                        "use optional chaining '?.[' to safely index a nullable object",
                    ))
                    .with_range(*range),
                );
            }
            self.check_member_index(rec, object, property, property_range, bind);
            return;
        }

        let Some(prop_name) = self.property_name(property, bind) else {
            let prop_ty = self.infer_type(rec, expr, bind);
            self.record_type(rec, property_range.start.offset, prop_ty);
            return;
        };
        let prop_name = prop_name.as_str();

        let obj_ty = self.infer_type(rec, object, bind);
        if self.reject_unknown_operand(&obj_ty, "access a member of", *range) {
            return;
        }
        if optional {
            self.require_nullable(rec, object, "'?.'", bind);
        }
        if !optional && obj_ty.is_nullable(&self.ty_table) {
            self.emit(
                Diagnostic::error(
                    ErrorCode::PossibleNullDereference,
                    format!(
                        "object is possibly null: cannot access property '{}' on nullable type '{}'",
                        prop_name,
                        obj_ty.display(&self.ty_table, &bind.interner)
                    ),
                )
                .with_suggestion(Suggestion::new(
                    "use optional chaining '?.' to safely access properties on a nullable object",
                ))
                .with_range(*range),
            );
        }

        let check_ty = obj_ty.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));

        if let Some((ty, auth)) = self.find_member_info(&check_ty, prop_name, bind) {
            if let Some(sid) = auth.sid {
                if sid < bind.arena.len()
                    && bind.interner.get(prop_name) == Some(bind.arena.get(sid).name)
                {
                    self.warn_if_deprecated(sid, prop_name, property_range, bind);
                }
                self.record_member_type(rec, property_range.start.offset, ty, sid);
            } else {
                if let Some(message) = auth.deprecated.as_deref() {
                    self.warn_deprecated_use(
                        usize::MAX,
                        prop_name,
                        property_range,
                        message,
                        auth.replaced_by.as_deref(),
                    );
                }
                self.record_type(rec, property_range.start.offset, ty);
            }
        } else {
            let prop_ty = self.infer_type(rec, expr, bind);
            self.record_type(rec, property_range.start.offset, prop_ty);
        }
        let should_check = !matches!(
            self.ty_table.get(check_ty.0),
            TypeKind::Primitive(vn_core::LangPrimitive::Never)
        );

        if optional && !should_check && obj_ty.is_nullable(&self.ty_table) {
            self.emit(
                Diagnostic::error(
                    ErrorCode::MissingProperty,
                    format!(
                        "property '{prop_name}' does not exist on type 'null': the value is always null, so '?.' can never reach it"
                    ),
                )
                .with_range(*range),
            );
        }

        use vn_core::extension_names::ExtensionKind;
        if let Some(mangled) =
            resolve_extension(self, ExtensionKind::Getter, &check_ty, prop_name, bind)
        {
            if let Some(received) = super::super::members::member_util::extension_site_args(
                self, bind, &mangled, &check_ty,
            ) {
                rec.desugar
                    .getter_type_args
                    .insert(property_range.start.offset, received);
            }
            rec.desugar
                .extension_members
                .insert(property_range.start.offset, mangled);
        } else if let Some(mangled) =
            resolve_extension(self, ExtensionKind::Method, &check_ty, prop_name, bind)
            && !bind.extensions.forwarded.contains(&mangled)
        {
            if let Some(received) = super::super::members::member_util::extension_site_args(
                self, bind, &mangled, &check_ty,
            ) {
                rec.desugar
                    .bound_type_args
                    .insert(property_range.start.offset, received);
            }
            rec.desugar
                .extension_bound
                .insert(property_range.start.offset, mangled);
        }

        self.check_member_side(object, &check_ty, prop_name, range, bind);
        if !self.cursor.is_assignment_target {
            self.check_accessor_side(&check_ty, prop_name, false, range, bind);
            if resolve_extension(self, ExtensionKind::Setter, &check_ty, prop_name, bind).is_some()
                && !rec
                    .desugar
                    .extension_members
                    .contains_key(&property_range.start.offset)
            {
                self.emit(
                    Diagnostic::error(
                        ErrorCode::NotAssignable,
                        format!("cannot read '{prop_name}': it has a setter and no getter"),
                    )
                    .with_range(*range),
                );
            }
        }

        if should_check && !self.member_exists_cached(&check_ty, prop_name, bind) {
            let candidates = self.collect_member_names(&check_ty, bind);
            let suggestion = closest_in_list(prop_name, &candidates)
                .map(|c| Suggestion::did_you_mean(c, *range));
            let forms = crate::checker_expressions::members::member_util::extension_receiver_forms(
                self, &check_ty, prop_name, bind,
            );
            let shown = check_ty.display(&self.ty_table, &bind.interner);
            let message = if forms.is_empty() {
                format!("property '{prop_name}' does not exist on type '{shown}'")
            } else {
                format!(
                    "property '{prop_name}' does not exist on type '{shown}': it is an extension for {}",
                    forms
                        .iter()
                        .map(|f| format!("'{f}'"))
                        .collect::<Vec<_>>()
                        .join(" and ")
                )
            };
            let mut diag =
                Diagnostic::error(ErrorCode::MissingProperty, message).with_range(*range);
            if let Some(s) = suggestion {
                diag = diag.with_suggestion(s);
            }
            self.emit(diag);
        }

        if rec.enabled {
            let final_mem_ty = self
                .find_member_info(&check_ty, prop_name, bind)
                .map(|(t, _)| t)
                .unwrap_or_else(|| self.infer_type(rec, expr, bind));

            let is_static = if let ExprKind::Identifier { name } = &arena.expr(object).kind {
                bind.type_symbol(bind.interner.resolve(*name))
                    .map(|sid| {
                        matches!(
                            bind.arena.get(sid).kind,
                            vn_sem::symbol::SymbolKind::Class
                                | vn_sem::symbol::SymbolKind::Interface
                                | vn_sem::symbol::SymbolKind::Enum
                                | vn_sem::symbol::SymbolKind::Namespace
                        )
                    })
                    .unwrap_or(false)
            } else {
                false
            };

            let check_kind = self.ty_table.get(check_ty.0);
            let is_enum = matches!(check_kind, TypeKind::EnumVariant { .. })
                || if let TypeKind::Named(n, _) = check_kind {
                    let n_str = self.resolve_bind_atom(bind, n);
                    bind.interner
                        .get(&n_str)
                        .and_then(|atom| {
                            bind.scopes
                                .get(bind.global_scope)
                                .resolve(atom, &bind.scopes)
                        })
                        .map(|sid| bind.arena.get(sid).kind == vn_sem::symbol::SymbolKind::Enum)
                        .unwrap_or(false)
                } else {
                    false
                };

            let final_mem_kind = self.ty_table.get(final_mem_ty.0);
            let member_kind = if is_enum {
                vn_sem::semantic_info::ResolvedMemberKind::EnumMember
            } else if rec
                .desugar
                .extension_members
                .contains_key(&property_range.start.offset)
                || rec
                    .desugar
                    .extension_bound
                    .contains_key(&property_range.start.offset)
            {
                if matches!(final_mem_kind, TypeKind::Fn(_)) {
                    vn_sem::semantic_info::ResolvedMemberKind::ExtensionMethod
                } else {
                    vn_sem::semantic_info::ResolvedMemberKind::ExtensionProperty
                }
            } else if is_static {
                if matches!(final_mem_kind, TypeKind::Fn(_)) {
                    vn_sem::semantic_info::ResolvedMemberKind::StaticMethod
                } else {
                    vn_sem::semantic_info::ResolvedMemberKind::StaticProperty
                }
            } else if matches!(final_mem_kind, TypeKind::Fn(_)) {
                vn_sem::semantic_info::ResolvedMemberKind::Method
            } else {
                vn_sem::semantic_info::ResolvedMemberKind::Property
            };

            let origin_module = match check_kind {
                TypeKind::Named(_, orig)
                | TypeKind::Generic(_, _, orig)
                | TypeKind::Unique(_, orig, _) => orig.map(|o| self.resolve_bind_atom(bind, o)),
                TypeKind::Primitive(p) => p.core_module().map(std::sync::Arc::from),
                TypeKind::Literal(l) => l.base().core_module().map(std::sync::Arc::from),
                TypeKind::This
                | TypeKind::Array(_)
                | TypeKind::Union(_)
                | TypeKind::Tuple(_)
                | TypeKind::Fn(_)
                | TypeKind::Record(_)
                | TypeKind::Interface(_)
                | TypeKind::EnumVariant { .. }
                | TypeKind::TypePredicate { .. } => None,
            };

            rec.member_resolutions.insert(
                property_range.start.offset,
                vn_sem::semantic_info::MemberResolution {
                    receiver_ty: check_ty,
                    member_name: std::sync::Arc::from(prop_name),
                    member_kind,
                    member_ty: final_mem_ty,
                    origin_module,
                    def_range: None,
                },
            );
        }

        self.check_member_access_rights(&obj_ty, prop_name, range, bind);
    }

    pub(in crate::checker_expressions) fn check_member_access_rights(
        &mut self,
        owner: &Type,
        prop_name: &str,
        range: &SourceRange,
        bind: &BindResult,
    ) {
        if let Some(class) = self.class_of(&owner, bind) {
            self.check_member_visibility(&class, prop_name, range, bind);
        }
    }
}

pub(crate) fn resolve_extension(
    checker: &mut Checker,
    kind: vn_core::extension_names::ExtensionKind,
    ty: &Type,
    member: &str,
    bind: &BindResult,
) -> Option<std::sync::Arc<str>> {
    let candidates = bind
        .extensions
        .matching(kind, *ty, member, &checker.ty_table, &|atom| {
            Some(checker.resolve_bind_atom(bind, atom))
        });
    let mut table = std::mem::take(std::sync::Arc::make_mut(&mut checker.ty_table));
    let chosen = candidates.into_iter().find(|mangled| {
        crate::checker_expressions::members::member_util::extension_applies(
            bind,
            &mut table,
            mangled,
            ty,
            &mut |constraint, bound, table| {
                std::mem::swap(std::sync::Arc::make_mut(&mut checker.ty_table), table);
                let fits = checker.types_compatible_cached(constraint, bound, Some(bind));
                std::mem::swap(std::sync::Arc::make_mut(&mut checker.ty_table), table);
                fits
            },
        )
    });
    checker.ty_table = std::sync::Arc::new(table);
    chosen
}
