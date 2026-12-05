use super::ids::{CheckerTyId, FunctionTypeId, InternedTypeKind, ObjectMembersId, TyListId};
use super::table::CheckerTyTable;
use crate::types::{FunctionType, ObjectTypeMember};
use vn_core::{LangPrimitive, TypeKind};

static ABSENT_FUNCTION: FunctionType = FunctionType {
    params: Vec::new(),
    return_type: CheckerTyId::ERROR,
    is_arrow: false,
    type_params: Vec::new(),
    type_param_defaults: Vec::new(),
    type_param_constraints: Vec::new(),
};

impl CheckerTyTable {
    pub fn get(&self, id: CheckerTyId) -> InternedTypeKind {
        self.base
            .entries
            .get(&id)
            .or_else(|| self.delta_entries.get(&id))
            .copied()
            .unwrap_or_else(|| {
                self.misses.record();
                TypeKind::Primitive(LangPrimitive::Error)
            })
    }

    pub fn contains(&self, id: CheckerTyId) -> bool {
        self.base.entries.contains_key(&id) || self.delta_entries.contains_key(&id)
    }

    pub fn get_list(&self, id: TyListId) -> &[CheckerTyId] {
        self.base
            .lists
            .get(&id)
            .or_else(|| self.delta_lists.get(&id))
            .map_or_else(|| self.absent(&[]), Vec::as_slice)
    }

    pub fn get_function(&self, id: FunctionTypeId) -> &FunctionType {
        self.base
            .functions
            .get(&id)
            .or_else(|| self.delta_functions.get(&id))
            .unwrap_or_else(|| self.absent(&ABSENT_FUNCTION))
    }

    pub fn get_object_members(&self, id: ObjectMembersId) -> &[ObjectTypeMember] {
        self.base
            .object_members
            .get(&id)
            .or_else(|| self.delta_object_members.get(&id))
            .map_or_else(|| self.absent(&[]), Vec::as_slice)
    }

    pub fn unresolved_count(&self) -> u32 {
        self.misses.count()
    }

    fn absent<'a, T: ?Sized>(&self, fallback: &'a T) -> &'a T {
        self.misses.record();
        fallback
    }

    pub fn contains_object_members(&self, id: ObjectMembersId) -> bool {
        self.base.object_members.contains_key(&id) || self.delta_object_members.contains_key(&id)
    }
}
