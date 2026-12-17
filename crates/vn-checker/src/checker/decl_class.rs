use super::foreign_classes::OwnerRef;
use super::recorder::Recorder;
use super::Checker;
use std::sync::Arc;
use vn_core::ast::ClassMember;
use vn_core::{Diagnostic, ErrorCode};
use vn_sem::bind::BindResult;
use vn_sem::types::{ClassMemberInfo, ClassMemberKind};

impl<'r> Checker<'r> {
    pub(super) fn check_class(
        &mut self,
        rec: &mut Recorder,
        c: &vn_core::ast::ClassDecl,
        bind: &BindResult,
    ) {
        if c.modifiers.is_abstract
            && let Some(id) = &c.id
        {
            let declared = self.declared_type_name(bind, *id, c.ast_id);
            self.generics.abstract_classes.insert(declared);
        }
        if let Some(parent) = c.super_class {
            self.check_expr(rec, parent, bind);
        }
        let name =
            c.id.map(|id| self.declared_type_name(bind, id, c.ast_id))
                .unwrap_or_else(|| Arc::from("<anon>"));
        let saved_class = self.cursor.current_class.replace(name);
        let saved_scope = self.cursor.current_scope;
        if let Some(cls_scope) = self.next_child_scope(bind) {
            self.cursor.current_scope = cls_scope;
        }

        let mut superclass_members = Vec::new();
        if let Some(cls_id) = c.id.as_ref() {
            let class_name = bind.interner.resolve(*cls_id);
            let chain = self.foreign_chain(class_name, OwnerRef::Current(bind));
            for level in chain.iter().skip(1) {
                let Some(entry) = level.owner.get().get_class_entry(&level.name) else {
                    continue;
                };
                for member in &entry.members {
                    let mut member = member.clone();
                    member.ty = self.reintern_foreign_ty(level.owner.get(), member.ty);
                    superclass_members.push(member);
                }
            }
        }

        self.check_class_type_names(c, bind);
        self.cursor.declaring_host = c.modifiers.is_declare;
        self.check_class_decorators(rec, c, bind);
        self.cursor.declaring_host = false;
        self.check_member_modifiers(c, bind);
        self.check_class_overrides(c, &superclass_members, bind);
        self.check_implements(
            c.id,
            &c.implements,
            !c.type_params.is_empty(),
            if c.is_struct { "struct" } else { "class" },
            bind,
        );
        self.check_construction_dispatch(c, &superclass_members, bind);
        self.check_member_names(c, bind);
        self.check_struct_constructor(c, bind);
        self.check_abstract_members(c, &superclass_members, bind);
        let outer_super = std::mem::replace(&mut self.cursor.super_reachable, true);
        let injected: Vec<Arc<str>> = c
            .type_params
            .iter()
            .map(|tp| Arc::from(bind.interner.resolve(tp.name)))
            .filter(|name: &Arc<str>| self.generics.active_type_params.insert(name.clone()))
            .collect();
        self.check_class_members(rec, c, bind);
        for name in injected {
            self.generics.active_type_params.remove(name.as_ref());
        }
        self.cursor.super_reachable = outer_super;

        self.cursor.current_scope = saved_scope;
        self.cursor.current_class = saved_class;
    }

    fn check_class_overrides(
        &mut self,
        c: &vn_core::ast::ClassDecl,
        superclass_members: &[vn_sem::types::ClassMemberInfo],
        bind: &BindResult,
    ) {
        for member in &c.body {
            self.check_override_kind(member, superclass_members, bind);
            match member {
                ClassMember::Method {
                    key,
                    modifiers,
                    range,
                    ..
                }
                | ClassMember::Getter {
                    key,
                    modifiers,
                    range,
                    ..
                }
                | ClassMember::Setter {
                    key,
                    modifiers,
                    range,
                    ..
                } => {
                    let is_override = modifiers.is_override;
                    let key_str = bind.interner.resolve(*key);
                    let exists_in_superclass = !modifiers.is_static
                        && superclass_members.iter().any(|m| {
                            m.name.as_ref() == key_str
                                && !m.is_static
                                && m.kind != ClassMemberKind::Constructor
                        });
                    if exists_in_superclass {
                        if let (true, ClassMember::Method { .. }, Some(class)) =
                            (is_override, member, self.cursor.current_class.clone())
                        {
                            self.check_override_signature(
                                &class,
                                key_str,
                                superclass_members,
                                *range,
                                bind,
                            );
                        }
                        if !is_override {
                            self.emit(
                                Diagnostic::error(
                                    ErrorCode::MissingOverride,
                                    format!("member '{}' overrides a member in the superclass but is missing the 'override' modifier", key_str),
                                )
                                .with_range(*range),
                            );
                        }
                    } else if is_override {
                        let message = if modifiers.is_static {
                            format!("static member '{key_str}' cannot be marked as override: statics are not inherited, so a static of the same name in a subclass is its own member")
                        } else {
                            format!("member '{key_str}' is marked as override but does not override any member in the superclass")
                        };
                        self.emit(
                            Diagnostic::error(ErrorCode::SpuriousOverride, message)
                                .with_range(*range),
                        );
                    }
                }
                ClassMember::Property {
                    key,
                    modifiers,
                    range,
                    ..
                } => {
                    let name = bind.interner.resolve(*key);
                    let inherited = superclass_members.iter().find(|m| {
                        m.name.as_ref() == name
                            && !m.is_static
                            && matches!(
                                m.kind,
                                ClassMemberKind::Property | ClassMemberKind::Variable
                            )
                    });
                    if let (false, Some(_)) = (modifiers.is_static, inherited) {
                        if !modifiers.is_override {
                            self.emit(
                                Diagnostic::error(
                                    ErrorCode::MissingOverride,
                                    format!("field '{name}' redeclares an inherited field but is missing the 'override' modifier"),
                                )
                                .with_range(*range),
                            );
                        } else if let Some(class) = self.cursor.current_class.clone() {
                            self.check_field_override_type(
                                &class,
                                name,
                                superclass_members,
                                *range,
                                bind,
                            );
                        }
                    }
                }
                ClassMember::Constructor { .. } | ClassMember::Field { .. } => {}
            }
        }
    }

    fn check_override_kind(
        &mut self,
        member: &ClassMember,
        superclass_members: &[ClassMemberInfo],
        bind: &BindResult,
    ) {
        #[derive(PartialEq)]
        enum Shape {
            Field,
            Accessor,
            Method,
        }
        let (key, own, range) = match member {
            ClassMember::Method { key, range, .. } => (key, Shape::Method, range),
            ClassMember::Property { key, range, .. } => (key, Shape::Field, range),
            ClassMember::Getter { key, range, .. } | ClassMember::Setter { key, range, .. } => {
                (key, Shape::Accessor, range)
            }
            ClassMember::Constructor { .. } | ClassMember::Field { .. } => return,
        };
        let name = bind.interner.resolve(*key);
        let mut inherited = superclass_members
            .iter()
            .filter(|m| m.name.as_ref() == name && !m.is_static)
            .filter_map(|m| match m.kind {
                ClassMemberKind::Property | ClassMemberKind::Variable => Some(Shape::Field),
                ClassMemberKind::Getter | ClassMemberKind::Setter => Some(Shape::Accessor),
                ClassMemberKind::Method | ClassMemberKind::Function => Some(Shape::Method),
                ClassMemberKind::Constructor | ClassMemberKind::Type(_) => None,
            })
            .peekable();
        if inherited.peek().is_none() || inherited.any(|shape| shape == own) {
            return;
        }
        self.emit(
            Diagnostic::error(
                ErrorCode::IncompatibleOverride,
                format!(
                    "'{name}' cannot replace an inherited member of another kind: a field, an accessor and a method are overridden only by their own kind"
                ),
            )
            .with_range(*range),
        );
    }

    fn check_member_modifiers(&mut self, c: &vn_core::ast::ClassDecl, bind: &BindResult) {
        if c.modifiers.is_declare || c.modifiers.is_native {
            return;
        }
        self.check_accessor_pairs(c, bind);
        let mut constructors = 0usize;
        for member in &c.body {
            let (key, modifiers, range, is_method_like, has_value) = match member {
                ClassMember::Method {
                    key,
                    modifiers,
                    range,
                    ..
                }
                | ClassMember::Getter {
                    key,
                    modifiers,
                    range,
                    ..
                }
                | ClassMember::Setter {
                    key,
                    modifiers,
                    range,
                    ..
                } => (key, modifiers, range, true, false),
                ClassMember::Property {
                    key,
                    modifiers,
                    range,
                    init,
                    ..
                } => (key, modifiers, range, false, init.is_some()),
                ClassMember::Constructor { range, .. } => {
                    constructors += 1;
                    if constructors == 2 {
                        self.emit(
                            Diagnostic::error(
                                ErrorCode::InvalidModifier,
                                "a class has one constructor: merge the two, using optional or default parameters",
                            )
                            .with_range(*range),
                        );
                    }
                    continue;
                }
                ClassMember::Field { .. } => continue,
            };
            let name = bind.interner.resolve(*key);
            let refuse = |this: &mut Self, message: String| {
                this.emit(
                    Diagnostic::error(ErrorCode::InvalidModifier, message).with_range(*range),
                );
            };
            if modifiers.is_abstract && !c.modifiers.is_abstract {
                refuse(
                    self,
                    format!("'{name}' is abstract, so its class must be declared `abstract`"),
                );
            }
            if modifiers.is_abstract && modifiers.is_static {
                refuse(
                    self,
                    format!("'{name}' cannot be both `abstract` and `static`"),
                );
            }
            if modifiers.is_abstract
                && modifiers.visibility == Some(vn_core::ast::Visibility::Private)
            {
                refuse(
                    self,
                    format!("'{name}' cannot be both `abstract` and `private`: nothing could implement it"),
                );
            }
            if modifiers.is_abstract && has_value {
                refuse(
                    self,
                    format!("'{name}' is abstract and cannot have an initializer"),
                );
            }
            if modifiers.is_mut && is_method_like {
                refuse(
                    self,
                    format!("'{name}' is not a field: `mut` applies only to fields"),
                );
            }
        }
    }

    fn check_accessor_pairs(&mut self, c: &vn_core::ast::ClassDecl, bind: &BindResult) {
        for member in &c.body {
            let ClassMember::Setter {
                key,
                param,
                modifiers,
                range,
                ..
            } = member
            else {
                continue;
            };
            let Some(set_ann) = param.type_ann.as_ref() else {
                continue;
            };
            let paired = c.body.iter().find_map(|other| match other {
                ClassMember::Getter {
                    key: other_key,
                    return_type: Some(ann),
                    modifiers: other_modifiers,
                    ..
                } if other_key == key && other_modifiers.is_static == modifiers.is_static => {
                    Some(ann)
                }
                ClassMember::Getter { .. }
                | ClassMember::Setter { .. }
                | ClassMember::Method { .. }
                | ClassMember::Property { .. }
                | ClassMember::Field { .. }
                | ClassMember::Constructor { .. } => None,
            });
            let Some(get_ann) = paired else {
                continue;
            };
            let got = self.resolve_type_node_cached(get_ann, bind);
            let taken = self.resolve_type_node_cached(set_ann, bind);
            if got.is_error() || taken.is_error() || got == taken {
                continue;
            }
            let name = bind.interner.resolve(*key);
            let got_s = got.display(&self.ty_table, &bind.interner);
            let taken_s = taken.display(&self.ty_table, &bind.interner);
            self.emit(
                Diagnostic::error(
                    ErrorCode::IncompatibleOverride,
                    format!(
                        "the getter of '{name}' returns '{got_s}' but its setter takes '{taken_s}': one property has one type"
                    ),
                )
                .with_range(*range),
            );
        }
    }
}
