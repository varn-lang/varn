use super::Checker;
use std::collections::BTreeMap;
use std::sync::Arc;
use vn_sem::bind::BindResult;
use vn_sem::output::{ForeignEnum, ForeignEnumMember};
use vn_sem::types::Type;

impl Checker<'_> {
    pub(super) fn collect_foreign_enums<'t>(
        &mut self,
        bind: &BindResult,
        types: impl Iterator<Item = &'t Type>,
    ) -> Vec<ForeignEnum> {
        let mut found: BTreeMap<(Arc<str>, Arc<str>), ForeignEnum> = BTreeMap::new();
        let keys: Vec<(Arc<str>, Arc<str>)> = types
            .flat_map(|ty| self.foreign_refs_in(bind, *ty))
            .collect();
        for key in keys {
            let (name, origin) = key.clone();
            if found.contains_key(&key) {
                continue;
            }
            let owner = self
                .resolver
                .module_bind(&origin)
                .or_else(|| self.resolver.stdlib_bind(&origin));
            let Some((owner, layout)) = owner.as_deref().and_then(|b| {
                use vn_sem::types::DeclKind;
                if !matches!(b.classify_decl(name.as_ref()), Some(DeclKind::Enum)) {
                    return None;
                }
                Some((b, b.enum_layout(&name)?))
            }) else {
                continue;
            };
            let variants = layout
                .into_iter()
                .map(|variant| vn_sem::output::ForeignVariant {
                    fields: variant
                        .fields
                        .iter()
                        .map(|(field, ty)| (field.clone(), self.reintern_foreign_ty(owner, *ty)))
                        .collect(),
                    name: variant.name,
                    tag: variant.tag,
                })
                .collect();
            let type_params = Self::declared_type_params(owner, &name);
            let members = owner
                .members_local(vn_sem::types::DeclKind::Enum, name.as_ref())
                .map(|members| {
                    members
                        .iter()
                        .map(|m| ForeignEnumMember {
                            kind: m.kind,
                            name: m.name.clone(),
                            ty: self.reintern_foreign_ty(owner, m.ty),
                            offset: m.offset,
                            is_static: m.is_static,
                            is_abstract: m.is_abstract,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let binding = bind
                .global_symbols()
                .find(|s| {
                    s.origin_module
                        .is_some_and(|m| self.resolve_bind_atom(bind, m) == origin)
                        && s.original_name
                            .is_some_and(|n| self.resolve_bind_atom(bind, n) == name)
                })
                .map(|s| self.resolve_bind_atom(bind, s.name))
                .or_else(|| {
                    self.resolver
                        .library()
                        .is_prelude_module(&origin)
                        .then(|| name.clone())
                });
            found.insert(
                key,
                ForeignEnum {
                    name,
                    origin,
                    binding,
                    type_params,
                    variants,
                    members,
                },
            );
        }
        found.into_values().collect()
    }

    fn declared_type_params(owner: &BindResult, name: &str) -> Vec<Arc<str>> {
        owner
            .type_symbol(name)
            .map(|id| {
                owner
                    .arena
                    .get(id)
                    .type_params
                    .iter()
                    .map(|p| Arc::from(owner.interner.resolve(*p)))
                    .collect()
            })
            .unwrap_or_default()
    }
}
