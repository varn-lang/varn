use super::*;

impl NameResolver for NameIndex {
    fn class_id(&self, name: &str) -> Option<ClassId> {
        self.classes.get(name).copied()
    }
    fn enum_id(&self, name: &str) -> Option<EnumId> {
        self.enums.get(name).copied()
    }
    fn foreign_enum_id(&self, name: &str, origin: &str) -> Option<EnumId> {
        self.foreign_enums
            .get(&(Arc::from(name), Arc::from(origin)))
            .copied()
    }
    fn foreign_class_id(&self, name: &str, origin: &str) -> Option<ClassId> {
        self.foreign_classes
            .get(&(Arc::from(name), Arc::from(origin)))
            .copied()
    }
    fn is_local_origin(&self, origin: &str) -> bool {
        origin == self.module.as_ref()
    }
    fn alias(&self, name: &str) -> Option<vn_sem::types::Type> {
        self.aliases.get(name).copied()
    }
    fn is_type_param(&self, name: &str) -> bool {
        self.type_params.contains(name)
    }
    fn reduced_union(
        &self,
        members: vn_sem::types::TyListId,
    ) -> Option<&[vn_sem::types::CheckerTyId]> {
        self.reduced_unions.get(&members).map(Vec::as_slice)
    }
    fn nominal_shape(
        &self,
        ty: vn_sem::types::Type,
    ) -> Option<(usize, &vn_sem::output::ResolvedShape)> {
        self.shapes.get(&ty).map(|(index, shape)| (*index, shape))
    }
}
