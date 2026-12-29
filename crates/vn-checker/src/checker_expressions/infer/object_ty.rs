use super::Checker;
use crate::checker::recorder::Recorder;
use std::sync::Arc;
use vn_core::ast::ExprId;
use vn_sem::bind::BindResult;
use vn_sem::types::{ObjectTypeMember, Type};

impl Checker<'_> {
    pub(crate) fn infer_object_type(
        &mut self,
        rec: &mut Recorder,
        properties: &[vn_core::ast::ObjectProp],
        bind: &BindResult,
        expr: ExprId,
    ) -> Type {
        let (members, duplicates) = self.infer_object_members(rec, properties, bind);
        let range = self.ast_arena.expr(expr).range;
        for name in duplicates {
            self.emit(
                vn_core::Diagnostic::error(
                    vn_core::ErrorCode::DuplicateRecordField,
                    format!("field '{name}' is given more than once: a record field is replaced with `with`, and when two spread records share it the later one wins"),
                )
                .with_range(range),
            );
        }
        Type::record(members, Arc::make_mut(&mut self.ty_table))
    }

    fn infer_object_members(
        &mut self,
        rec: &mut Recorder,
        properties: &[vn_core::ast::ObjectProp],
        bind: &BindResult,
    ) -> (Vec<ObjectTypeMember>, Vec<String>) {
        let mut members = Vec::new();
        let mut duplicates = Vec::new();
        let mut from_spread: Vec<bool> = Vec::new();
        for prop in properties {
            match prop {
                vn_core::ast::ObjectProp::Property { key, value, .. } => {
                    let Some(name) = prop_key_name(key) else {
                        continue;
                    };
                    let ty = self.infer_type(rec, *value, bind);
                    put_member(
                        &mut members,
                        &mut duplicates,
                        &mut from_spread,
                        false,
                        ObjectTypeMember::Property {
                            name,
                            ty: ty.0,
                            optional: false,
                            readonly: false,
                        },
                    );
                }
                vn_core::ast::ObjectProp::Spread { argument, .. } => {
                    let spread_ty = self.infer_type(rec, *argument, bind);
                    let Some(fields) = self.data_fields(&spread_ty, bind) else {
                        continue;
                    };
                    let copied: Vec<ObjectTypeMember> =
                        if let vn_core::TypeKind::Record(mid) = self.ty_table.get(spread_ty.0) {
                            self.ty_table.get_object_members(mid).to_vec()
                        } else {
                            fields
                                .iter()
                                .map(|(name, ty)| ObjectTypeMember::Property {
                                    name: name.clone(),
                                    ty: ty.0,
                                    optional: false,
                                    readonly: false,
                                })
                                .collect()
                        };
                    for mut member in copied {
                        if let ObjectTypeMember::Property { readonly, .. } = &mut member {
                            *readonly = false;
                        }
                        put_member(
                            &mut members,
                            &mut duplicates,
                            &mut from_spread,
                            true,
                            member,
                        );
                    }
                    rec.desugar.spread_fields.insert(argument.index(), fields);
                }
            }
        }
        (members, duplicates)
    }
}

pub(super) fn prop_key_name(key: &vn_core::ast::expr::PropKey) -> Option<Arc<str>> {
    match key {
        vn_core::ast::expr::PropKey::Identifier(n) | vn_core::ast::expr::PropKey::Str(n) => {
            Some(Arc::from(n.as_str()))
        }
        vn_core::ast::expr::PropKey::Int(n) => Some(Arc::from(n.to_string())),
    }
}

fn member_name(member: &ObjectTypeMember) -> Option<&Arc<str>> {
    match member {
        ObjectTypeMember::Property { name, .. } | ObjectTypeMember::Method { name, .. } => {
            Some(name)
        }
        ObjectTypeMember::Callable { .. } => None,
    }
}

fn put_member(
    members: &mut Vec<ObjectTypeMember>,
    duplicates: &mut Vec<String>,
    from_spread: &mut Vec<bool>,
    spread: bool,
    member: ObjectTypeMember,
) {
    let existing = member_name(&member)
        .and_then(|name| members.iter().position(|m| member_name(m) == Some(name)));
    match existing {
        Some(at) => {
            let name = member_name(&member).map(|n| n.to_string());
            if !(spread && from_spread[at]) {
                duplicates.extend(name);
            }
            members[at] = member;
            from_spread[at] = spread;
        }
        None => {
            members.push(member);
            from_spread.push(spread);
        }
    }
}
