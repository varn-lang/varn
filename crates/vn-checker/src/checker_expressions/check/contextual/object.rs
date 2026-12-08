use crate::checker::recorder::Recorder;
use crate::checker::Checker;
use vn_core::ast::{ExprId, ObjectProp};
use vn_core::{Diagnostic, ErrorCode, TypeKind};
use vn_sem::bind::BindResult;
use vn_sem::types::{ObjectTypeMember, Type, TypeContext};

use super::prop_key_str;
impl<'r> Checker<'r> {
    pub(in super::super) fn check_object_with_context(
        &mut self,
        rec: &mut Recorder,
        expr: ExprId,
        properties: &[ObjectProp],
        is_hash: bool,
        bind: &BindResult,
    ) {
        let expected = self
            .expected_for(expr)
            .map(|t| t.non_nullified(&mut *std::sync::Arc::make_mut(&mut self.ty_table)));
        let expected_is_nominal = matches!(
            expected.map(|t| self.ty_table.get(t.0)),
            Some(TypeKind::Named(..) | TypeKind::Generic(..))
        );
        if !is_hash && !expected_is_nominal {
            self.emit(
                Diagnostic::error(
                    ErrorCode::RecordRequiresHash,
                    "a record is written `#{ x: 1 }`: `{ ... }` without a nominal type in context is a struct literal, write it with `#`",
                )
                .with_range(self.ast_arena.expr(expr).range),
            );
        }
        if is_hash && expected_is_nominal {
            self.emit(
                Diagnostic::error(
                    ErrorCode::RecordRequiresHash,
                    "a struct literal is written `{ x: 1 }`: `#{ ... }` is always a record, write it without `#`",
                )
                .with_range(self.ast_arena.expr(expr).range),
            );
        }
        let expected_members: Vec<ObjectTypeMember> = if let Some(ty) = expected {
            if let Some(cached) = self.members.expected_object_members_cache.get(&ty) {
                cached.clone()
            } else {
                let ty_kind = self.ty_table.get(ty.0);
                let resolved = match ty_kind {
                    TypeKind::Record(mid) | TypeKind::Interface(mid) => {
                        self.ty_table.get_object_members(mid).to_vec()
                    }
                    TypeKind::Named(name_atom, origin_atom)
                    | TypeKind::Generic(name_atom, _, origin_atom) => {
                        let resolve_atom = |a: vn_core::Atom| -> String {
                            bind.interner
                                .try_resolve(a)
                                .map(str::to_string)
                                .or_else(|| self.ty_table.name(a).map(str::to_string))
                                .unwrap_or_default()
                        };
                        let name = resolve_atom(name_atom);
                        let origin: Option<String> = origin_atom.map(resolve_atom);
                        let view = vn_sem::bind::BindView::new(bind, self.resolver);
                        let members = view
                            .type_members(vn_sem::types::DeclKind::Class, &name, origin.as_deref())
                            .or_else(|| {
                                view.type_members(
                                    vn_sem::types::DeclKind::Interface,
                                    &name,
                                    origin.as_deref(),
                                )
                            })
                            .or_else(|| {
                                view.type_members(
                                    vn_sem::types::DeclKind::Namespace,
                                    &name,
                                    origin.as_deref(),
                                )
                            })
                            .or_else(|| {
                                view.type_members(
                                    vn_sem::types::DeclKind::Enum,
                                    &name,
                                    origin.as_deref(),
                                )
                            })
                            .unwrap_or_default();

                        let mapping = match self.ty_table.get(ty.0) {
                            TypeKind::Generic(_, args, _) => {
                                let args: Vec<Type> = self
                                    .ty_table
                                    .get_list(args)
                                    .iter()
                                    .map(|id| Type::resolved(*id))
                                    .collect();
                                let mapping_origin: Option<std::sync::Arc<str>> = match origin_atom
                                {
                                    Some(a) => {
                                        let s = resolve_atom(a);
                                        if s.is_empty() || s.as_str() == bind.source_file.as_ref() {
                                            None
                                        } else {
                                            Some(std::sync::Arc::from(s))
                                        }
                                    }
                                    None => None,
                                };
                                crate::checker_expressions::members::member_util::generic_mapping(
                                    self.resolver,
                                    &name,
                                    &args,
                                    mapping_origin.as_ref(),
                                    bind,
                                )
                            }
                            TypeKind::Primitive(_)
                            | TypeKind::Literal(_)
                            | TypeKind::This
                            | TypeKind::Array(_)
                            | TypeKind::Union(_)
                            | TypeKind::Tuple(_)
                            | TypeKind::Named(..)
                            | TypeKind::Fn(_)
                            | TypeKind::Record(_)
                            | TypeKind::Interface(_)
                            | TypeKind::EnumVariant { .. }
                            | TypeKind::TypePredicate { .. } => rustc_hash::FxHashMap::default(),
                        };
                        let table = &mut *std::sync::Arc::make_mut(&mut self.ty_table);

                        members
                            .into_iter()
                            .map(|m| {
                                let ty = m.ty.map_generics(&mapping, table);
                                let m_kind = table.get(ty.0);
                                if let TypeKind::Fn(fid) = m_kind {
                                    let ft = table.get_function(fid).clone();
                                    ObjectTypeMember::Method {
                                        name: m.name,
                                        params: ft.params.clone(),
                                        return_type: ft.return_type,
                                        optional: m.is_optional,
                                        is_arrow: ft.is_arrow,
                                        type_params: ft.type_params.clone(),
                                    }
                                } else {
                                    ObjectTypeMember::Property {
                                        name: m.name,
                                        ty: ty.0,
                                        optional: m.is_optional,
                                        readonly: m.is_readonly,
                                    }
                                }
                            })
                            .collect()
                    }
                    TypeKind::Primitive(_)
                    | TypeKind::Literal(_)
                    | TypeKind::This
                    | TypeKind::Array(_)
                    | TypeKind::Union(_)
                    | TypeKind::Tuple(_)
                    | TypeKind::Fn(_)
                    | TypeKind::EnumVariant { .. }
                    | TypeKind::TypePredicate { .. } => Vec::new(),
                };
                self.members
                    .expected_object_members_cache
                    .insert(ty, resolved.clone());
                resolved
            }
        } else {
            Vec::new()
        };

        let struct_literal = !is_hash
            && expected_is_nominal
            && expected.is_some_and(|t| t.builtin_of(&self.ty_table).is_none())
            && (!expected_members.is_empty()
                || expected.is_some_and(|t| self.is_struct_type(&t, bind)));
        let mut diagnosed = false;
        for prop in properties {
            match prop {
                ObjectProp::Property { key, value, .. } => {
                    let key_str = prop_key_str(key);
                    if struct_literal
                        && let Some(name) = key_str
                        && !expected_members.iter().any(|m| match m {
                            ObjectTypeMember::Property { name: member, .. }
                            | ObjectTypeMember::Method { name: member, .. } => {
                                member.as_ref() == name
                            }
                            ObjectTypeMember::Callable { .. } => false,
                        })
                    {
                        diagnosed = true;
                        let owner = expected.map_or_else(String::new, |t| {
                            t.display(&self.ty_table, &bind.interner).to_string()
                        });
                        self.emit(
                            Diagnostic::error(
                                ErrorCode::MissingProperty,
                                format!("property '{name}' does not exist on type '{owner}'"),
                            )
                            .with_range(self.ast_arena.expr(*value).range),
                        );
                    }
                    let prop_expected = key_str.and_then(|k| {
                        expected_members.iter().find_map(|m| match m {
                            ObjectTypeMember::Property { name, ty, .. } if name.as_ref() == k => {
                                Some(Type::resolved(*ty))
                            }
                            ObjectTypeMember::Property { .. }
                            | ObjectTypeMember::Method { .. }
                            | ObjectTypeMember::Callable { .. } => None,
                        })
                    });
                    self.with_expected(prop_expected, |c| c.check_expr(rec, *value, bind));
                    if let Some(expected) = &prop_expected {
                        let actual = self.infer_type(rec, *value, bind);
                        if !actual.is_error()
                            && !self.value_fits(rec, expected, &actual, Some(*value), Some(bind))
                        {
                            let actual_s = actual.display(&self.ty_table, &bind.interner);
                            let expected_s = expected.display(&self.ty_table, &bind.interner);
                            self.emit(
                                Diagnostic::error(
                                    ErrorCode::TypeMismatch,
                                    format!(
                                        "type mismatch: property '{}' is '{}', expected '{}'",
                                        key_str.unwrap_or("?"),
                                        actual_s,
                                        expected_s
                                    ),
                                )
                                .with_range(self.ast_arena.expr(*value).range),
                            );
                        }
                    }
                }
                ObjectProp::Spread { argument, .. } => {
                    if struct_literal {
                        self.emit(
                            Diagnostic::error(
                                ErrorCode::RecordRequiresHash,
                                "a struct literal has a fixed layout and cannot spread another value: write every field, or copy with `value with { field: x }`",
                            )
                            .with_range(self.ast_arena.expr(*argument).range),
                        );
                    }
                    self.check_expr(rec, *argument, bind);
                    let spread = self.infer_type(rec, *argument, bind);
                    self.reject_dynamic_operand(
                        &spread,
                        "spread",
                        self.ast_arena.expr(*argument).range,
                    );
                }
            }
        }
        if struct_literal
            && let Some(target) = expected
            && self.is_struct_type(&target, bind)
            && (diagnosed || self.literal_fits(rec, &target, expr, bind, 0))
        {
            rec.adopt_literal(expr.index(), target);
        }
        if is_hash && let Some(target) = expected {
            self.literal_fits(rec, &target, expr, bind, 0);
        }
    }
}
