use super::{
    BackendTy, LiteralStrId, ShapeField, ShapeId, SigId, TyId, TyListId, UnionId, UniqueId,
};
use crate::tables::Signature;

#[derive(Debug, Default, Clone)]
pub struct TyTable {
    pub(super) literal_strings: Vec<std::sync::Arc<str>>,
    pub(super) entries: Vec<BackendTy>,
    pub(super) dedup: rustc_hash::FxHashMap<BackendTy, u32>,
    pub(super) lists: Vec<Vec<BackendTy>>,
    pub(super) signatures: Vec<Signature>,
    pub(super) signature_ids: rustc_hash::FxHashMap<Signature, u32>,
    pub(super) shapes: Vec<Vec<ShapeField>>,
    pub(super) shape_names: Vec<Option<std::sync::Arc<str>>>,
    pub(super) shape_interfaces: Vec<Option<std::sync::Arc<str>>>,
    pub(super) named_shapes: rustc_hash::FxHashMap<usize, u32>,
    pub(super) unions: Vec<Vec<BackendTy>>,
    pub(super) named_unions: rustc_hash::FxHashMap<std::sync::Arc<str>, u32>,
    pub(super) pending_union: Option<UnionId>,
    pub(super) referenced_unions: rustc_hash::FxHashSet<u32>,
    pub(super) plain_enums: rustc_hash::FxHashSet<u32>,
    pub(super) open_aliases: Vec<std::sync::Arc<str>>,
    pub(super) params: Vec<super::TypeParamInfo>,
    pub(super) open_params: Vec<super::params::OpenParams>,
    pub(super) outermost_touched: Option<usize>,
    pub(super) param_bounds: rustc_hash::FxHashMap<u32, BackendTy>,
    pub(super) uniques: Vec<std::sync::Arc<str>>,
}

impl TyTable {
    pub fn intern_literal_str(&mut self, text: &str) -> LiteralStrId {
        if let Some(at) = self.literal_strings.iter().position(|s| s.as_ref() == text) {
            return LiteralStrId(at as u32);
        }
        let id = LiteralStrId(self.literal_strings.len() as u32);
        self.literal_strings.push(std::sync::Arc::from(text));
        id
    }

    pub fn literal_str(&self, id: LiteralStrId) -> Option<&str> {
        self.literal_strings.get(id.0 as usize).map(|s| s.as_ref())
    }

    pub fn intern(&mut self, ty: BackendTy) -> TyId {
        if let Some(&i) = self.dedup.get(&ty) {
            return TyId(i);
        }
        let i = self.entries.len() as u32;
        self.entries.push(ty);
        self.dedup.insert(ty, i);
        TyId(i)
    }

    pub fn get(&self, id: TyId) -> BackendTy {
        self.entries[id.0 as usize]
    }

    pub fn intern_list(&mut self, tys: &[BackendTy]) -> TyListId {
        if tys.is_empty() {
            return TyListId::NONE;
        }
        if let Some(i) = self.lists.iter().position(|l| l.as_slice() == tys) {
            return TyListId(i as u32);
        }
        let i = self.lists.len() as u32;
        self.lists.push(tys.to_vec());
        TyListId(i)
    }

    pub fn get_list(&self, id: TyListId) -> &[BackendTy] {
        if id == TyListId::NONE {
            return &[];
        }
        &self.lists[id.0 as usize]
    }

    pub fn contains(&self, id: TyId) -> bool {
        (id.0 as usize) < self.entries.len()
    }

    pub fn contains_list(&self, id: TyListId) -> bool {
        id == TyListId::NONE || (id.0 as usize) < self.lists.len()
    }

    pub fn intern_signature(&mut self, signature: Signature) -> SigId {
        if let Some(&i) = self.signature_ids.get(&signature) {
            return SigId(i);
        }
        let i = self.signatures.len() as u32;
        self.signatures.push(signature.clone());
        self.signature_ids.insert(signature, i);
        SigId(i)
    }

    pub fn signature(&self, id: SigId) -> Option<&Signature> {
        self.signatures.get(id.0 as usize)
    }

    pub fn signatures(&self) -> &[Signature] {
        &self.signatures
    }

    pub fn mark_plain_enum(&mut self, id: crate::EnumId) {
        self.plain_enums.insert(id.0);
    }

    pub fn plain_enum_ids(&self) -> rustc_hash::FxHashSet<u32> {
        self.plain_enums.clone()
    }

    pub fn is_plain_enum(&self, id: crate::EnumId) -> bool {
        self.plain_enums.contains(&id.0)
    }

    pub fn enter_alias(&mut self, name: &str) -> bool {
        if self.open_aliases.iter().any(|open| open.as_ref() == name) {
            return false;
        }
        self.open_aliases.push(std::sync::Arc::from(name));
        true
    }

    pub fn leave_alias(&mut self) {
        self.open_aliases.pop();
    }

    pub fn intern_unique(&mut self, name: &str) -> UniqueId {
        if let Some(at) = self.uniques.iter().position(|known| known.as_ref() == name) {
            return UniqueId(at as u32);
        }
        self.uniques.push(std::sync::Arc::from(name));
        UniqueId(self.uniques.len() as u32 - 1)
    }

    pub fn unique_name(&self, id: UniqueId) -> Option<&str> {
        self.uniques.get(id.0 as usize).map(|name| name.as_ref())
    }

    pub fn intern_shape(&mut self, fields: Vec<ShapeField>) -> ShapeId {
        let structural = self
            .shapes
            .iter()
            .zip(&self.shape_names)
            .position(|(known, name)| name.is_none() && *known == fields);
        if let Some(i) = structural {
            return ShapeId(i as u32);
        }
        self.shapes.push(fields);
        self.shape_names.push(None);
        self.shape_interfaces.push(None);
        ShapeId(self.shapes.len() as u32 - 1)
    }

    pub fn named_shape(&self, key: usize) -> Option<ShapeId> {
        self.named_shapes.get(&key).map(|&i| ShapeId(i))
    }

    pub fn reserve_named_shape(
        &mut self,
        key: usize,
        name: std::sync::Arc<str>,
        interface: Option<std::sync::Arc<str>>,
    ) -> ShapeId {
        let id = self.shapes.len() as u32;
        self.shapes.push(Vec::new());
        self.shape_names.push(Some(name));
        self.shape_interfaces.push(interface);
        self.named_shapes.insert(key, id);
        ShapeId(id)
    }

    pub fn fill_named_shape(&mut self, id: ShapeId, fields: Vec<ShapeField>) {
        self.shapes[id.0 as usize] = fields;
    }

    pub fn shape_name(&self, id: ShapeId) -> Option<&std::sync::Arc<str>> {
        self.shape_names.get(id.0 as usize)?.as_ref()
    }

    pub fn shape_interface(&self, id: ShapeId) -> Option<&std::sync::Arc<str>> {
        self.shape_interfaces.get(id.0 as usize)?.as_ref()
    }

    pub fn get_shape(&self, id: ShapeId) -> &[ShapeField] {
        &self.shapes[id.0 as usize]
    }

    pub fn contains_shape(&self, id: ShapeId) -> bool {
        (id.0 as usize) < self.shapes.len()
    }

    pub fn intern_union(&mut self, members: Vec<BackendTy>) -> UnionId {
        if let Some(i) = self.unions.iter().enumerate().position(|(i, known)| {
            *known == members && !self.named_unions.values().any(|n| *n as usize == i)
        }) {
            return UnionId(i as u32);
        }
        self.unions.push(members);
        UnionId(self.unions.len() as u32 - 1)
    }

    pub fn reference_named_union(&mut self, name: &str) -> Option<UnionId> {
        let id = *self.named_unions.get(name)?;
        self.referenced_unions.insert(id);
        Some(UnionId(id))
    }

    pub fn is_referenced(&self, id: UnionId) -> bool {
        self.referenced_unions.contains(&id.0)
    }

    pub fn discard_union(&mut self, id: UnionId) {
        self.named_unions.retain(|_, at| *at != id.0);
    }

    pub fn reserve_named_union(&mut self, name: &str) -> UnionId {
        let id = self.unions.len() as u32;
        self.unions.push(Vec::new());
        self.named_unions.insert(std::sync::Arc::from(name), id);
        self.pending_union = Some(UnionId(id));
        UnionId(id)
    }

    pub fn take_pending_union(&mut self) -> Option<UnionId> {
        self.pending_union.take()
    }

    pub fn fill_union(&mut self, id: UnionId, members: Vec<BackendTy>) {
        self.unions[id.0 as usize] = members;
    }

    pub fn union_name(&self, id: UnionId) -> Option<&std::sync::Arc<str>> {
        self.named_unions
            .iter()
            .find(|(_, at)| **at == id.0)
            .map(|(name, _)| name)
    }

    pub fn get_union(&self, id: UnionId) -> &[BackendTy] {
        &self.unions[id.0 as usize]
    }

    pub fn contains_union(&self, id: UnionId) -> bool {
        (id.0 as usize) < self.unions.len()
    }
}
