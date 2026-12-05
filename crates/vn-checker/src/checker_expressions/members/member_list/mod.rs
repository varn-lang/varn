use std::sync::Arc;

use vn_core::TypeKind;
use vn_sem::bind::BindResult;
use vn_sem::types::{CheckerTyTable, ObjectTypeMember, Type};

mod declared;
mod nominal;
mod primitive;

use nominal::list_nominal;
use primitive::list_primitive;

pub(super) struct Ctx<'a> {
    pub(super) resolver: &'a dyn vn_sem::resolver::ImportResolver,
    pub(super) bind: &'a BindResult,
    pub(super) table: &'a mut CheckerTyTable,
    pub(super) results: &'a mut Vec<vn_sem::semantic_info::ResolvedMemberSummary>,
    pub(super) seen: &'a mut rustc_hash::FxHashSet<Arc<str>>,
}

impl Ctx<'_> {
    fn push(
        &mut self,
        name: Arc<str>,
        ty: Type,
        kind: vn_sem::semantic_info::ResolvedMemberKind,
        is_static: bool,
        optional: bool,
        readonly: bool,
    ) {
        if self.seen.insert(name.clone()) {
            self.results
                .push(vn_sem::semantic_info::ResolvedMemberSummary {
                    name,
                    ty,
                    kind,
                    is_static,
                    optional,
                    readonly,
                    def_line: None,
                    def_col: 0,
                    is_async: false,
                    is_generator: false,
                    doc: None,
                    visibility: None,
                    owner: None,
                });
        }
    }
}

pub fn get_members_of_type(
    resolver: &dyn vn_sem::resolver::ImportResolver,
    ty: &Type,
    bind: &BindResult,
    table: &mut CheckerTyTable,
) -> Vec<vn_sem::semantic_info::ResolvedMemberSummary> {
    let mut results: Vec<vn_sem::semantic_info::ResolvedMemberSummary> = Vec::new();
    let mut seen = rustc_hash::FxHashSet::default();

    let view = vn_sem::bind::BindView::new(bind, resolver);
    let resolved = vn_sem::resolve::expand_alias(*ty, Some(&view), table);
    let ty = &resolved;
    let ty_kind = table.get(ty.0);
    let mut ctx = Ctx {
        resolver,
        bind,
        table,
        results: &mut results,
        seen: &mut seen,
    };
    match ty_kind {
        TypeKind::Record(mid) | TypeKind::Interface(mid) => {
            for m in ctx.table.get_object_members(mid).to_vec() {
                match m {
                    ObjectTypeMember::Property {
                        name,
                        ty,
                        optional,
                        readonly,
                    } => {
                        ctx.push(
                            name.clone(),
                            Type::resolved(ty),
                            vn_sem::semantic_info::ResolvedMemberKind::Property,
                            false,
                            optional,
                            readonly,
                        );
                    }
                    ObjectTypeMember::Method {
                        name,
                        params,
                        return_type,
                        is_arrow,
                        type_params,
                        ..
                    } => {
                        let fn_ty = Type::fn_(
                            vn_sem::types::FunctionType {
                                params: params.clone(),
                                return_type,
                                is_arrow,
                                type_params: type_params.clone(),
                                type_param_defaults: Vec::new(),
                                type_param_constraints: Vec::new(),
                            },
                            ctx.table,
                        );
                        ctx.push(
                            name.clone(),
                            fn_ty,
                            vn_sem::semantic_info::ResolvedMemberKind::Method,
                            false,
                            false,
                            true,
                        );
                    }
                    ObjectTypeMember::Callable { .. } => {}
                }
            }
        }
        TypeKind::Tuple(list) => {
            let elems = ctx.table.get_list(list).to_vec();
            for (idx, elem) in elems.iter().enumerate() {
                ctx.push(
                    Arc::from(idx.to_string()),
                    Type::resolved(*elem),
                    vn_sem::semantic_info::ResolvedMemberKind::Property,
                    false,
                    false,
                    false,
                );
            }
            ctx.push(
                Arc::from(vn_core::MemberKey::Length.name()),
                Type::Int,
                vn_sem::semantic_info::ResolvedMemberKind::Property,
                false,
                false,
                true,
            );
        }
        TypeKind::Array(inner) => list_nominal(
            &mut ctx,
            Arc::from(vn_core::BuiltinType::Array.name()),
            Some(Arc::from(vn_core::BuiltinType::Array.core_module())),
            &[Type::resolved(inner)],
        ),
        TypeKind::Named(cn_atom, origin_atom) | TypeKind::Generic(cn_atom, _, origin_atom) => {
            let cn: Arc<str> = Arc::from(super::member_atom::resolve_atom_text(bind, cn_atom));
            let origin: Option<Arc<str>> =
                origin_atom.map(|o| Arc::from(super::member_atom::resolve_atom_text(bind, o)));
            let args: Vec<Type> = if let TypeKind::Generic(_, args_list, _) = ty_kind {
                ctx.table
                    .get_list(args_list)
                    .iter()
                    .map(|id| Type::resolved(*id))
                    .collect()
            } else {
                Vec::new()
            };
            let origin_modules: Vec<String> = origin.iter().map(|o| o.to_string()).collect();
            let is_enum = super::is_enum_type(resolver, bind, &cn, &origin_modules);
            list_nominal(&mut ctx, cn, origin, &args);
            if is_enum {
                for (key, ty) in [
                    (vn_core::MemberKey::Name, Type::Str),
                    (vn_core::MemberKey::VariantName, Type::Str),
                    (vn_core::MemberKey::Tag, Type::Int),
                    (vn_core::MemberKey::RawValue, Type::Int),
                ] {
                    ctx.push(
                        Arc::from(key.name()),
                        ty,
                        vn_sem::semantic_info::ResolvedMemberKind::Property,
                        false,
                        false,
                        true,
                    );
                }
            }
        }
        TypeKind::Primitive(vn_core::LangPrimitive::Str) => {
            ctx.push(
                Arc::from(vn_core::MemberKey::Length.name()),
                Type::Int,
                vn_sem::semantic_info::ResolvedMemberKind::Property,
                false,
                false,
                true,
            );
            list_primitive(&mut ctx, vn_core::LangPrimitive::Str);
        }
        TypeKind::Primitive(p) => {
            list_primitive(&mut ctx, p);
        }
        TypeKind::Literal(l) => {
            list_primitive(&mut ctx, l.base());
        }
        TypeKind::Union(list) | TypeKind::Intersection(list) => {
            let variants: Vec<Type> = ctx
                .table
                .get_list(list)
                .to_vec()
                .iter()
                .map(|id| Type::resolved(*id))
                .collect();
            let mut per_variant = Vec::with_capacity(variants.len());
            for v in &variants {
                if matches!(
                    ctx.table.get(v.0),
                    TypeKind::Primitive(
                        vn_core::LangPrimitive::Dynamic | vn_core::LangPrimitive::Error
                    )
                ) {
                    continue;
                }
                per_variant.push(get_members_of_type(resolver, v, bind, &mut *ctx.table));
            }
            if let Some((first, rest)) = per_variant.split_first() {
                for m in first {
                    if rest.iter().all(|o| o.iter().any(|x| x.name == m.name))
                        && ctx.seen.insert(m.name.clone())
                    {
                        ctx.results.push(m.clone());
                    }
                }
            }
        }
        TypeKind::This
        | TypeKind::Fn(_)
        | TypeKind::EnumVariant { .. }
        | TypeKind::TypePredicate { .. } => {}
    }

    super::member_extension::collect_extension_members(
        ctx.results,
        ctx.seen,
        ty,
        resolver,
        bind,
        ctx.table,
    );
    results
}
