use vn_core::TypeLiteral;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct TyId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct LiteralStrId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct TyListId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ShapeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct UnionId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeField {
    pub name: std::sync::Arc<str>,
    pub ty: BackendTy,
    pub optional: bool,
    pub readonly: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ClassId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct EnumId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct SigId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct FnId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ModuleId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct LocalId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum DynReason {
    HostBoundary,

    Union(UnionId),

    IndexSignature,

    Declared,

    Callable,

    Awaitable(TyId),

    Yields(TyId),

    Range(TyId),

    TaskHandle(TyId),

    ClassObject(TyId),

    CoreMember,

    Spread,

    Interface(ShapeId),

    Shape(ShapeId),

    Unrecorded,

    Generic,

    Boxed,

    Runtime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum BackendTy {
    Literal(TypeLiteral<LiteralStrId>),
    Num(vn_core::NumKind),
    Bool,
    Char,

    Str,
    Bytes,
    Decimal,
    BigInt,
    Array(TyId),
    Map(TyId, TyId),
    Set(TyId),
    Tuple(TyListId),
    Class(ClassId),
    Enum(EnumId),
    Fn(SigId),

    Nullable(TyId),
    Void,
    Never,
    Dynamic(DynReason),
}

impl BackendTy {
    pub const INT: Self = Self::Num(vn_core::NumKind::INT);
    pub const FLOAT: Self = Self::Num(vn_core::NumKind::FLOAT);

    pub fn representation(self) -> Self {
        match self {
            BackendTy::Literal(TypeLiteral::Int(_)) => BackendTy::INT,
            BackendTy::Literal(TypeLiteral::Str(_)) => BackendTy::Str,
            BackendTy::Literal(TypeLiteral::Bool(_)) => BackendTy::Bool,
            BackendTy::Literal(TypeLiteral::Char(_)) => BackendTy::Char,
            other @ BackendTy::Num(_)
            | other @ BackendTy::Bool
            | other @ BackendTy::Char
            | other @ BackendTy::Str
            | other @ BackendTy::Bytes
            | other @ BackendTy::Decimal
            | other @ BackendTy::BigInt
            | other @ BackendTy::Array(_)
            | other @ BackendTy::Map(..)
            | other @ BackendTy::Set(_)
            | other @ BackendTy::Tuple(_)
            | other @ BackendTy::Class(_)
            | other @ BackendTy::Enum(_)
            | other @ BackendTy::Fn(_)
            | other @ BackendTy::Nullable(_)
            | other @ BackendTy::Void
            | other @ BackendTy::Never
            | other @ BackendTy::Dynamic(_) => other,
        }
    }

    pub fn is_boxed(self) -> bool {
        matches!(
            self,
            BackendTy::Decimal
                | BackendTy::BigInt
                | BackendTy::Void
                | BackendTy::Never
                | BackendTy::Dynamic(_)
        )
    }

    pub fn field_kind(self, types: &TyTable) -> Option<vn_core::FieldKind> {
        if let BackendTy::Nullable(_) = self {
            return self
                .non_nullable(types)
                .exact_field_kind()
                .map(vn_core::FieldKind::nullable);
        }
        self.exact_field_kind().map(vn_core::FieldKind::exact)
    }

    fn exact_field_kind(self) -> Option<vn_core::RuntimeKind> {
        use vn_core::RuntimeKind as T;
        match self {
            BackendTy::Literal(_) => self.representation().exact_field_kind(),
            BackendTy::Num(vn_core::NumKind::Int(vn_core::IntKind::U64)) => None,
            BackendTy::Num(k) => Some(T::of_num(k)),
            BackendTy::Bool => Some(T::Bool),
            BackendTy::Str => Some(T::Str),
            BackendTy::Bytes => Some(T::Bytes),
            BackendTy::Char => Some(T::Char),
            BackendTy::Decimal => Some(T::Decimal),
            BackendTy::BigInt => Some(T::BigInt),
            BackendTy::Array(_) => Some(T::Array),
            BackendTy::Set(_) => Some(T::Set),
            BackendTy::Map(..) => Some(T::Map),
            BackendTy::Class(_) => Some(T::Class),
            BackendTy::Tuple(_) => Some(T::Tuple),
            BackendTy::Enum(_) => Some(T::Enum),
            BackendTy::Fn(_) | BackendTy::Dynamic(DynReason::Callable) => Some(T::Function),
            BackendTy::Dynamic(DynReason::Range(_)) => Some(T::Range),
            BackendTy::Dynamic(DynReason::TaskHandle(_)) => Some(T::TaskHandle),
            BackendTy::Dynamic(
                DynReason::HostBoundary
                | DynReason::Union(_)
                | DynReason::IndexSignature
                | DynReason::Declared
                | DynReason::Awaitable(_)
                | DynReason::Yields(_)
                | DynReason::ClassObject(_)
                | DynReason::CoreMember
                | DynReason::Spread
                | DynReason::Interface(_)
                | DynReason::Shape(_)
                | DynReason::Unrecorded
                | DynReason::Generic
                | DynReason::Boxed
                | DynReason::Runtime,
            )
            | BackendTy::Nullable(_)
            | BackendTy::Void
            | BackendTy::Never => None,
        }
    }

    pub fn non_nullable(self, t: &TyTable) -> BackendTy {
        self.non_nullable_with_depth(t, 0)
    }

    fn non_nullable_with_depth(self, t: &TyTable, depth: usize) -> BackendTy {
        const DEPTH_LIMIT: usize = 32;
        match self {
            BackendTy::Nullable(inner) if depth < DEPTH_LIMIT && t.contains(inner) => {
                t.get(inner).non_nullable_with_depth(t, depth + 1)
            }
            other @ BackendTy::Literal(_)
            | other @ BackendTy::Num(_)
            | other @ BackendTy::Bool
            | other @ BackendTy::Char
            | other @ BackendTy::Str
            | other @ BackendTy::Bytes
            | other @ BackendTy::Decimal
            | other @ BackendTy::BigInt
            | other @ BackendTy::Array(_)
            | other @ BackendTy::Map(..)
            | other @ BackendTy::Set(_)
            | other @ BackendTy::Tuple(_)
            | other @ BackendTy::Class(_)
            | other @ BackendTy::Enum(_)
            | other @ BackendTy::Fn(_)
            | other @ BackendTy::Nullable(_)
            | other @ BackendTy::Void
            | other @ BackendTy::Never
            | other @ BackendTy::Dynamic(_) => other,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct TyTable {
    literal_strings: Vec<std::sync::Arc<str>>,
    entries: Vec<BackendTy>,
    dedup: rustc_hash::FxHashMap<BackendTy, u32>,
    lists: Vec<Vec<BackendTy>>,
    shapes: Vec<Vec<ShapeField>>,
    shape_names: Vec<Option<std::sync::Arc<str>>>,
    named_shapes: rustc_hash::FxHashMap<usize, u32>,
    unions: Vec<Vec<BackendTy>>,
    named_unions: rustc_hash::FxHashMap<std::sync::Arc<str>, u32>,
    pending_union: Option<UnionId>,
    referenced_unions: rustc_hash::FxHashSet<u32>,
    open_aliases: Vec<std::sync::Arc<str>>,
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
        if let Some(i) = self.lists.iter().position(|l| l.as_slice() == tys) {
            return TyListId(i as u32);
        }
        let i = self.lists.len() as u32;
        self.lists.push(tys.to_vec());
        TyListId(i)
    }

    pub fn get_list(&self, id: TyListId) -> &[BackendTy] {
        &self.lists[id.0 as usize]
    }

    pub fn contains(&self, id: TyId) -> bool {
        (id.0 as usize) < self.entries.len()
    }

    pub fn contains_list(&self, id: TyListId) -> bool {
        (id.0 as usize) < self.lists.len()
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
        ShapeId(self.shapes.len() as u32 - 1)
    }

    pub fn named_shape(&self, key: usize) -> Option<ShapeId> {
        self.named_shapes.get(&key).map(|&i| ShapeId(i))
    }

    pub fn reserve_named_shape(&mut self, key: usize, name: std::sync::Arc<str>) -> ShapeId {
        let id = self.shapes.len() as u32;
        self.shapes.push(Vec::new());
        self.shape_names.push(Some(name));
        self.named_shapes.insert(key, id);
        ShapeId(id)
    }

    pub fn fill_named_shape(&mut self, id: ShapeId, fields: Vec<ShapeField>) {
        self.shapes[id.0 as usize] = fields;
    }

    pub fn shape_name(&self, id: ShapeId) -> Option<&std::sync::Arc<str>> {
        self.shape_names.get(id.0 as usize)?.as_ref()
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

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct PortableTable {
    literal_strings: Vec<String>,
    entries: Vec<BackendTy>,
    lists: Vec<Vec<BackendTy>>,
}

impl TyTable {
    pub fn to_portable(&self) -> PortableTable {
        PortableTable {
            literal_strings: self.literal_strings.iter().map(|s| s.to_string()).collect(),
            entries: self.entries.clone(),
            lists: self.lists.clone(),
        }
    }

    pub fn from_portable(portable: PortableTable) -> TyTable {
        let mut table = TyTable {
            literal_strings: portable
                .literal_strings
                .into_iter()
                .map(|s| std::sync::Arc::from(s.as_str()))
                .collect(),
            entries: portable.entries,
            lists: portable.lists,
            ..TyTable::default()
        };
        for (index, entry) in table.entries.iter().enumerate() {
            table.dedup.entry(*entry).or_insert(index as u32);
        }
        table
    }

    pub fn import_ty(&mut self, from: &TyTable, ty: BackendTy) -> Option<BackendTy> {
        match ty {
            BackendTy::Literal(TypeLiteral::Str(id)) => {
                let text = from.literal_str(id)?.to_owned();
                Some(BackendTy::Literal(TypeLiteral::Str(
                    self.intern_literal_str(&text),
                )))
            }
            BackendTy::Literal(_)
            | BackendTy::Num(_)
            | BackendTy::Bool
            | BackendTy::Char
            | BackendTy::Str
            | BackendTy::Bytes
            | BackendTy::Decimal
            | BackendTy::BigInt
            | BackendTy::Void
            | BackendTy::Never => Some(ty),
            BackendTy::Array(inner) => Some(BackendTy::Array(self.import_id(from, inner)?)),
            BackendTy::Set(inner) => Some(BackendTy::Set(self.import_id(from, inner)?)),
            BackendTy::Nullable(inner) => Some(BackendTy::Nullable(self.import_id(from, inner)?)),
            BackendTy::Map(key, value) => Some(BackendTy::Map(
                self.import_id(from, key)?,
                self.import_id(from, value)?,
            )),
            BackendTy::Tuple(list) => {
                if !from.contains_list(list) {
                    return None;
                }
                let items: Option<Vec<BackendTy>> = from
                    .get_list(list)
                    .to_vec()
                    .into_iter()
                    .map(|item| self.import_ty(from, item))
                    .collect();
                Some(BackendTy::Tuple(self.intern_list(&items?)))
            }
            BackendTy::Dynamic(reason) => match reason {
                DynReason::HostBoundary
                | DynReason::IndexSignature
                | DynReason::Declared
                | DynReason::Callable
                | DynReason::CoreMember
                | DynReason::Spread
                | DynReason::Unrecorded
                | DynReason::Generic
                | DynReason::Boxed
                | DynReason::Runtime => Some(ty),
                DynReason::Awaitable(_)
                | DynReason::Yields(_)
                | DynReason::Range(_)
                | DynReason::TaskHandle(_)
                | DynReason::ClassObject(_)
                | DynReason::Interface(_)
                | DynReason::Shape(_)
                | DynReason::Union(_) => None,
            },
            BackendTy::Class(_) | BackendTy::Enum(_) | BackendTy::Fn(_) => None,
        }
    }

    fn import_id(&mut self, from: &TyTable, id: TyId) -> Option<TyId> {
        if !from.contains(id) {
            return None;
        }
        let imported = self.import_ty(from, from.get(id))?;
        Some(self.intern(imported))
    }
}
