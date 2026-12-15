use crate::checker::Checker;
use std::sync::Arc;
use vn_core::TypeKind;
use vn_sem::bind::BindResult;
use vn_sem::types::{ObjectTypeMember, Type};

impl<'r> Checker<'r> {
    pub(crate) fn find_member_info(
        &mut self,
        ty: &Type,
        key: &str,
        bind: &BindResult,
    ) -> Option<(Type, super::member_auth::MemberAuth)> {
        let (member, auth) = self.find_declared_member(ty, key, bind)?;
        Some((self.bound_to_receiver(member, *ty), auth))
    }

    pub(crate) fn find_declared_member(
        &mut self,
        ty: &Type,
        key: &str,
        bind: &BindResult,
    ) -> Option<(Type, super::member_auth::MemberAuth)> {
        let ty_key = (self.member_input(*ty, bind), Arc::from(key));
        if let Some(res) = self.members.member_type_cache.get(&ty_key) {
            return res.clone();
        }

        let res = self.find_member_info_uncached(ty, key, bind);
        self.members.member_type_cache.insert(ty_key, res.clone());
        res
    }

    pub(super) fn find_member_info_uncached(
        &mut self,
        ty: &Type,
        key: &str,
        bind: &BindResult,
    ) -> Option<(Type, super::member_auth::MemberAuth)> {
        let resolved = self.member_input(*ty, bind);
        let ty = &resolved;
        let ty_kind = self.ty_table.get(ty.0);
        let res = match ty_kind {
            TypeKind::EnumVariant {
                enum_name,
                payload_ty,
                ..
            } => self.member_enum_variant(enum_name, payload_ty, key, bind),
            TypeKind::Named(name_atom, origin_atom) => {
                self.member_named(ty, name_atom, origin_atom, key, bind)
            }
            TypeKind::Generic(name_atom, args_list, origin_atom) => {
                self.member_generic(name_atom, args_list, origin_atom, key, bind)
            }
            TypeKind::Record(mid) | TypeKind::Interface(mid) => self.member_object(mid, key),
            TypeKind::Union(list) => self.member_union(list, key, bind),
            TypeKind::Array(inner) => self.member_array(inner, key, bind),
            kind @ (TypeKind::Primitive(_) | TypeKind::Unique(..) | TypeKind::Literal(_)) => {
                self.member_scalar(&kind, key, bind)
            }
            TypeKind::Tuple(_) if key == vn_core::MemberKey::Length.name() => {
                Some((Type::Int, super::member_auth::MemberAuth::none()))
            }
            TypeKind::This
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::TypePredicate { .. } => None,
        };
        if res.is_none()
            && key == vn_core::MemberKey::From.name()
            && let Some(from) = self.enum_from_member(ty, bind)
        {
            return Some((from, super::member_auth::MemberAuth::none()));
        }
        if res.is_none() && ty.builtin_of(&self.ty_table) == Some(vn_core::BuiltinType::Class) {
            let instance = ty.builtin_arg(0, &self.ty_table);
            return self.find_member_info_uncached(&instance, key, bind);
        }
        if res.is_none() && self.cursor.owner_lookup_depth == 0 {
            use crate::checker_expressions::check::members::resolve_extension;
            use vn_core::extension_names::ExtensionKind;
            let receiver = *ty;
            let method = resolve_extension(self, ExtensionKind::Method, ty, key, bind);
            let getter = resolve_extension(self, ExtensionKind::Getter, ty, key, bind);
            if let Some(mangled) = method
                && let Some(sym_ty) =
                    super::member_util::extension_method_type(self, bind, &mangled, &receiver)
            {
                return Some((
                    sym_ty,
                    super::member_util::extension_method_auth(bind, &mangled),
                ));
            }
            if let Some(mangled) = getter.as_ref()
                && let Some(sym_ty) =
                    super::member_util::extension_getter_type(self, bind, mangled, &receiver)
            {
                return Some((
                    sym_ty,
                    super::member_util::extension_method_auth(bind, mangled),
                ));
            }
            if let Some(mangled) = resolve_extension(self, ExtensionKind::Setter, ty, key, bind)
                && let Some(value) =
                    super::member_util::extension_setter_type(self, bind, &mangled, &receiver)
            {
                return Some((
                    value,
                    super::member_util::extension_method_auth(bind, &mangled),
                ));
            }
        }
        res
    }
    pub(crate) fn find_member(
        &mut self,
        ty: &Type,
        key: &str,
        bind: &BindResult,
    ) -> Option<ObjectTypeMember> {
        let resolved = self.member_input(*ty, bind);
        let ty = &resolved;
        let ty_kind = self.ty_table.get(ty.0);
        let res = match ty_kind {
            TypeKind::EnumVariant {
                enum_name,
                variant_name: _,
                type_args: _,
                payload_ty,
            } => {
                if key == vn_core::MemberKey::Name.name() {
                    return Some(ObjectTypeMember::Property {
                        name: Arc::from(key),
                        ty: Type::Str.0,
                        optional: false,
                        readonly: true,
                    });
                }
                if key == vn_core::MemberKey::Tag.name() {
                    return Some(ObjectTypeMember::Property {
                        name: Arc::from(key),
                        ty: Type::Int.0,
                        optional: false,
                        readonly: true,
                    });
                }
                if let Some(res) = self.find_member(&Type::resolved(payload_ty), key, bind) {
                    return Some(res);
                }
                let enum_name_str = self.resolve_bind_atom(bind, enum_name).to_string();
                let named = Type::named(
                    enum_name_str,
                    &mut *std::sync::Arc::make_mut(&mut self.ty_table),
                );
                return self.find_member(&named, key, bind);
            }
            TypeKind::Record(mid) | TypeKind::Interface(mid) => self
                .ty_table
                .get_object_members(mid)
                .iter()
                .find(|m| m.name() == key)
                .cloned(),
            TypeKind::Named(name_atom, origin_atom) => {
                let name: Arc<str> = self.resolve_bind_atom(bind, name_atom);
                if name.as_ref() == vn_core::well_known::WILDCARD_MODULE {
                    if let Some(origin_atom) = origin_atom {
                        let origin_path = self.resolve_bind_atom(bind, origin_atom).to_string();
                        let exports = if self.resolver.library().is_known_module(&origin_path) {
                            Some(self.resolver.stdlib_exports(&origin_path))
                        } else {
                            let mut visiting = Vec::new();
                            Some(self.resolver.module_exports(&origin_path, &mut visiting))
                        };
                        if let Some(exports) = exports
                            && let Some(sym) = exports.get(key)
                        {
                            let mut sym_ty = sym.ty.unwrap_or(Type::Dynamic);
                            if let Some(origin) = &sym.origin_module {
                                let origin_str = self.resolve_bind_atom(bind, *origin).to_string();
                                let table = std::sync::Arc::make_mut(&mut self.ty_table);
                                let origin_atom = table.intern_name(&origin_str);
                                sym_ty = sym_ty.with_origin(origin_atom, table);
                            }
                            return Some(ObjectTypeMember::Property {
                                name: Arc::from(key),
                                ty: sym_ty.0,
                                optional: false,
                                readonly: true,
                            });
                        }
                    }
                    return None;
                }
                if let Some(entry) = bind.get_class_entry(name.as_ref())
                    && let Some(m) = entry.members.iter().find(|m| m.name.as_ref() == key)
                {
                    return Some(ObjectTypeMember::Property {
                        name: m.name.clone(),
                        ty: m.ty.0,
                        optional: m.is_optional,
                        readonly: m.is_readonly,
                    });
                }
                if let Some(parent) = bind.class_parents.get(name.as_ref()) {
                    let parent = parent.clone();
                    let named = self.parent_type(&parent);
                    return self.find_member(&named, key, bind);
                }
                None
            }
            TypeKind::Generic(name_atom, args_list, origin_atom) => {
                let name: Arc<str> = self.resolve_bind_atom(bind, name_atom);
                if let Some(entry) = bind.get_class_entry(name.as_ref())
                    && let Some(m) = entry.members.iter().find(|m| m.name.as_ref() == key)
                {
                    let origin: Option<Arc<str>> =
                        origin_atom.map(|o| self.resolve_bind_atom(bind, o));
                    let args: Vec<Type> = self
                        .ty_table
                        .get_list(args_list)
                        .iter()
                        .map(|id| Type::resolved(*id))
                        .collect();
                    let mapping = super::member_util::generic_mapping(
                        self.resolver,
                        name.as_ref(),
                        &args,
                        origin.as_ref(),
                        bind,
                    );
                    return Some(ObjectTypeMember::Property {
                        name: m.name.clone(),
                        ty: if mapping.is_empty() {
                            m.ty.0
                        } else {
                            m.ty.map_generics(
                                &mapping,
                                &mut *std::sync::Arc::make_mut(&mut self.ty_table),
                            )
                            .0
                        },
                        optional: m.is_optional,
                        readonly: m.is_readonly,
                    });
                }
                if let Some(parent) = bind.class_parents.get(name.as_ref()) {
                    let parent = parent.clone();
                    let named = self.parent_type(&parent);
                    return self.find_member(&named, key, bind);
                }
                None
            }
            TypeKind::Primitive(_)
            | TypeKind::Unique(..)
            | TypeKind::Literal(_)
            | TypeKind::This
            | TypeKind::Array(_)
            | TypeKind::Union(_)
            | TypeKind::Tuple(_)
            | TypeKind::Fn(_)
            | TypeKind::TypePredicate { .. } => None,
        };
        if res.is_none() && self.cursor.owner_lookup_depth == 0 {
            use crate::checker_expressions::check::members::resolve_extension;
            use vn_core::extension_names::ExtensionKind;
            let receiver = *ty;
            let method = resolve_extension(self, ExtensionKind::Method, ty, key, bind);
            let getter = resolve_extension(self, ExtensionKind::Getter, ty, key, bind);
            let setter = resolve_extension(self, ExtensionKind::Setter, ty, key, bind);
            if let Some(mangled) = method
                && let Some(sym) =
                    super::member_util::extension_method_type(self, bind, &mangled, &receiver)
            {
                let sym_kind = self.ty_table.get(sym.0);
                let (params, return_type, type_params) = match sym_kind {
                    vn_core::TypeKind::Fn(fid) => {
                        let ft = self.ty_table.get_function(fid).clone();
                        (ft.params, ft.return_type, ft.type_params)
                    }
                    vn_core::TypeKind::Primitive(_)
                    | vn_core::TypeKind::Unique(..)
                    | vn_core::TypeKind::Literal(_)
                    | vn_core::TypeKind::This
                    | vn_core::TypeKind::Array(_)
                    | vn_core::TypeKind::Union(_)
                    | vn_core::TypeKind::Tuple(_)
                    | vn_core::TypeKind::Named(..)
                    | vn_core::TypeKind::Generic(..)
                    | vn_core::TypeKind::Record(_)
                    | vn_core::TypeKind::Interface(_)
                    | vn_core::TypeKind::EnumVariant { .. }
                    | vn_core::TypeKind::TypePredicate { .. } => {
                        (vec![], Type::Dynamic.0, Vec::new())
                    }
                };
                return Some(ObjectTypeMember::Method {
                    name: Arc::from(key),
                    params,
                    return_type,
                    optional: false,
                    is_arrow: false,
                    type_params,
                });
            }
            if let Some(mangled) = getter.as_ref()
                && let Some(sym) =
                    super::member_util::extension_getter_type(self, bind, mangled, &receiver)
            {
                let has_setter = setter.is_some();
                return Some(ObjectTypeMember::Property {
                    name: Arc::from(key),
                    ty: sym.0,
                    optional: false,
                    readonly: !has_setter,
                });
            }
            if let Some(mangled) = setter.as_ref()
                && let Some(value) =
                    super::member_util::extension_setter_type(self, bind, mangled, &receiver)
            {
                return Some(ObjectTypeMember::Property {
                    name: Arc::from(key),
                    ty: value.0,
                    optional: false,
                    readonly: false,
                });
            }
        }
        res
    }
}
