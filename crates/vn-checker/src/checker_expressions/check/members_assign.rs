use super::members::resolve_extension;
use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use rustc_hash::FxHashSet;
use vn_core::ast::operators::Visibility;
use vn_core::ast::{Arg, ExprId, ExprKind};
use vn_core::source::SourceRange;
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::{BindResult, TypeContext};
use vn_sem::types::{ClassMemberInfo, ClassMemberKind, ObjectTypeMember, Type};

pub(super) struct ClassRef {
    name: String,
    origin: Option<String>,
}

impl ClassRef {
    pub(super) fn identity(&self) -> (&str, Option<&str>) {
        (&self.name, self.origin.as_deref())
    }
}

impl<'r> Checker<'r> {
    fn assigns_through_optional_chain(&self, target: ExprId) -> bool {
        let arena = self.ast_arena;
        let mut current = target;
        loop {
            match &arena.expr(current).kind {
                ExprKind::Member { optional: true, .. } => return true,
                ExprKind::Member { object, .. } => current = *object,
                ExprKind::Call { callee, .. } => current = *callee,
                ExprKind::Paren { expression } | ExprKind::NonNull { expression } => {
                    current = *expression
                }
                ExprKind::IntLiteral { .. }
                | ExprKind::FloatLiteral { .. }
                | ExprKind::BigIntLiteral { .. }
                | ExprKind::DecimalLiteral { .. }
                | ExprKind::StrLiteral { .. }
                | ExprKind::CharLiteral { .. }
                | ExprKind::BoolLiteral { .. }
                | ExprKind::NullLiteral
                | ExprKind::Template { .. }
                | ExprKind::TaggedTemplate { .. }
                | ExprKind::Identifier { .. }
                | ExprKind::Missing
                | ExprKind::This
                | ExprKind::Super
                | ExprKind::ImportMeta(_)
                | ExprKind::Array { .. }
                | ExprKind::Object { .. }
                | ExprKind::Unary { .. }
                | ExprKind::Update { .. }
                | ExprKind::Binary { .. }
                | ExprKind::Logical { .. }
                | ExprKind::Assign { .. }
                | ExprKind::Conditional { .. }
                | ExprKind::New { .. }
                | ExprKind::Function { .. }
                | ExprKind::Arrow { .. }
                | ExprKind::Sequence { .. }
                | ExprKind::Await { .. }
                | ExprKind::Yield { .. }
                | ExprKind::Spread { .. }
                | ExprKind::Pipeline { .. }
                | ExprKind::Range { .. }
                | ExprKind::Try { .. }
                | ExprKind::As { .. }
                | ExprKind::Match { .. }
                | ExprKind::Is { .. }
                | ExprKind::With { .. }
                | ExprKind::MetaAccess { .. } => return false,
            }
        }
    }

    pub(super) fn check_extension_assignment(
        &mut self,
        rec: &mut Recorder,
        target: ExprId,
        bind: &BindResult,
    ) {
        let arena = self.ast_arena;
        let target_range = arena.expr(target).range;
        if self.assigns_through_optional_chain(target) {
            self.emit(
                Diagnostic::error(
                    ErrorCode::NotAssignable,
                    "cannot assign through an optional chain: `a?.b = v` would skip the write when `a` is null, so test `a != null` first",
                )
                .with_range(target_range),
            );
            return;
        }
        let indexed = self.is_index_access(rec, target, bind);
        if indexed && let ExprKind::Member { object, .. } = &arena.expr(target).kind {
            let obj_ty = self.infer_type(rec, *object, bind);
            if matches!(self.ty_table.get(obj_ty.0), TypeKind::Tuple(_)) {
                self.plan_tuple_slot(rec, target, bind);
                return;
            }
            let immutable = match self.ty_table.get(obj_ty.0) {
                TypeKind::Tuple(_) => None,
                TypeKind::Record(_) => {
                    Some("cannot assign to a field of a record: records are immutable, use `with`")
                }
                TypeKind::Primitive(vn_core::LangPrimitive::Str) | TypeKind::Literal(_) => {
                    Some("cannot assign to a character of a string: strings are immutable")
                }
                TypeKind::Primitive(_)
                | TypeKind::Unique(..)
                | TypeKind::This
                | TypeKind::Array(_)
                | TypeKind::Union(_)
                | TypeKind::Named(..)
                | TypeKind::Generic(..)
                | TypeKind::Fn(_)
                | TypeKind::Interface(_)
                | TypeKind::EnumVariant { .. }
                | TypeKind::TypePredicate { .. } => None,
            };
            let immutable = immutable.or_else(|| {
                obj_ty
                    .is_readonly_view(&self.ty_table)
                    .then_some("cannot assign through a read-only view: it only reads")
            });
            if let Some(message) = immutable {
                self.emit(
                    Diagnostic::error(ErrorCode::NotAssignable, message).with_range(target_range),
                );
            }
            return;
        }
        let ExprKind::Member {
            object, property, ..
        } = &arena.expr(target).kind
        else {
            return;
        };
        let (object, property) = (*object, *property);
        let Some(prop_name) = self.property_name(property, bind) else {
            return;
        };
        let prop_name = prop_name.as_str();

        let obj_ty = self.infer_type(rec, object, bind);
        let non_null = obj_ty.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table));
        if let Some(mangled) = resolve_extension(
            self,
            vn_core::extension_names::ExtensionKind::Setter,
            &non_null,
            prop_name,
            bind,
        ) {
            rec.desugar
                .extension_set_members
                .insert(target_range.start.offset, mangled);
        }
        self.check_accessor_side(&obj_ty, prop_name, true, &target_range, bind);
        if self.plan_value_update(rec, target, bind) {
            return;
        }
        let record_field = matches!(self.ty_table.get(non_null.0), TypeKind::Record(_));
        if record_field {
            self.emit(
                Diagnostic::error(
                    ErrorCode::NotAssignable,
                    format!("cannot assign to field '{prop_name}' of a record through an optional chain: use `with`"),
                )
                .with_range(target_range),
            );
            return;
        }
        let frozen = (matches!(
            self.find_member(&obj_ty, prop_name, bind),
            Some(ObjectTypeMember::Property { readonly: true, .. })
        ) || self.declared_readonly(&obj_ty, prop_name, bind))
            && !self.is_construction_of_own_field(object, prop_name, bind);
        if frozen {
            self.emit(
                Diagnostic::error(
                    ErrorCode::NotAssignable,
                    format!("cannot assign to readonly property '{prop_name}'"),
                )
                .with_range(target_range),
            );
        }
    }

    pub(super) fn class_of(&self, ty: &Type, bind: &BindResult) -> Option<ClassRef> {
        let (name, origin) = match self.ty_table.get(ty.0) {
            TypeKind::Named(name, origin) | TypeKind::Generic(name, _, origin) => (name, origin),
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::Record(_)
            | TypeKind::Interface(_)
            | TypeKind::EnumVariant { .. }
            | TypeKind::TypePredicate { .. } => return None,
        };
        let origin = origin
            .map(|o| self.resolve_bind_atom(bind, o).to_string())
            .filter(|o| o.as_str() != bind.source_file.as_ref());
        Some(ClassRef {
            name: self.resolve_bind_atom(bind, name).to_string(),
            origin,
        })
    }

    pub(super) fn check_member_visibility(
        &mut self,
        class: &ClassRef,
        prop_name: &str,
        range: &SourceRange,
        bind: &BindResult,
    ) {
        let Some(members) = vn_sem::bind::BindView::new(bind, self.resolver)
            .class_entry(&class.name, class.origin.as_deref())
        else {
            return;
        };
        let Some(m) = members
            .members
            .iter()
            .find(|m| m.name.as_ref() == prop_name)
        else {
            return;
        };
        if let Some((code, message)) = self.visibility_refusal(class, m, bind) {
            self.emit(Diagnostic::error(code, message).with_range(*range));
        }
    }

    pub(super) fn visibility_refusal(
        &self,
        class: &ClassRef,
        m: &ClassMemberInfo,
        bind: &BindResult,
    ) -> Option<(ErrorCode, String)> {
        let class_name = class.name.as_str();
        let prop_name = m.name.as_ref();
        match m.visibility {
            Some(Visibility::Private) => {
                let owner = self
                    .inheriting_declarer(class_name, m, bind)
                    .unwrap_or_else(|| class_name.into());
                (class.origin.is_some()
                    || self.cursor.current_class.as_deref() != Some(owner.as_ref()))
                .then(|| {
                    (
                        ErrorCode::PrivateMemberAccess,
                        format!(
                            "property '{prop_name}' is private and only accessible within class '{owner}'"
                        ),
                    )
                })
            }
            Some(Visibility::Protected) => {
                let authorized = self.cursor.current_class.as_deref().is_some_and(|c| {
                    (class.origin.is_none() && c == class_name)
                        || self.descends_from(c, class_name, class.origin.as_deref(), bind)
                });
                (!authorized).then(|| {
                    (
                        ErrorCode::ProtectedMemberAccess,
                        format!(
                            "property '{prop_name}' is protected and only accessible within class '{class_name}' and its subclasses"
                        ),
                    )
                })
            }
            None | Some(Visibility::Public) => None,
        }
    }

    pub(super) fn check_new_field_visibility(
        &mut self,
        class: &ClassRef,
        args: &[Arg],
        bind: &BindResult,
    ) {
        let Some(entry) = vn_sem::bind::BindView::new(bind, self.resolver)
            .class_entry(&class.name, class.origin.as_deref())
        else {
            return;
        };
        if !entry.is_struct {
            return;
        }
        let fields: Vec<&str> = entry
            .members
            .iter()
            .filter(|m| {
                !m.is_static
                    && matches!(
                        m.kind,
                        ClassMemberKind::Property | ClassMemberKind::Variable
                    )
            })
            .map(|m| m.name.as_ref())
            .collect();
        if fields.is_empty() {
            return;
        }
        let mut named_labels = FxHashSet::default();
        for arg in args {
            if let Arg::Named { label, .. } = arg {
                named_labels.insert(label.as_str());
            }
        }
        let has_named = !named_labels.is_empty();
        let mut positional_idx = 0usize;
        for arg in args {
            match arg {
                Arg::Named { label, value } => {
                    let at = self.ast_arena.expr(*value).range;
                    self.check_member_visibility(class, label.as_str(), &at, bind);
                }
                Arg::Positional(value) => {
                    if has_named {
                        while positional_idx < fields.len()
                            && named_labels.contains(fields[positional_idx])
                        {
                            positional_idx += 1;
                        }
                    }
                    if let Some(field) = fields.get(positional_idx) {
                        let at = self.ast_arena.expr(*value).range;
                        self.check_member_visibility(class, field, &at, bind);
                    }
                    positional_idx += 1;
                }
                Arg::Spread(_) => {}
            }
        }
    }

    pub(super) fn is_construction_of_own_field(
        &self,
        object: ExprId,
        field: &str,
        bind: &BindResult,
    ) -> bool {
        self.cursor.in_constructor
            && matches!(self.ast_arena.expr(object).kind, ExprKind::This)
            && self
                .cursor
                .current_class
                .as_deref()
                .and_then(|class| bind.get_class_entry(class))
                .is_some_and(|entry| {
                    entry
                        .members
                        .iter()
                        .any(|m| m.name.as_ref() == field && !m.is_static)
                })
    }
}
