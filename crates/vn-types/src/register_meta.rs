#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum SlotKind {
    Int,
    U64,
    Float,
    F32,
    Bool,
    Char,

    Variant,

    Str,

    Ref,
    #[default]
    Dynamic,
}

impl SlotKind {
    pub const fn array_storage(self) -> vn_core::ArrayStorage {
        use vn_core::ArrayStorage;
        match self {
            SlotKind::Int => ArrayStorage::Int,
            SlotKind::U64 => ArrayStorage::U64,
            SlotKind::Float => ArrayStorage::Float,
            SlotKind::F32 => ArrayStorage::F32,
            SlotKind::Char => ArrayStorage::Char,
            SlotKind::Bool => ArrayStorage::Bool,
            SlotKind::Ref => ArrayStorage::Ref,
            SlotKind::Str | SlotKind::Variant | SlotKind::Dynamic => ArrayStorage::Boxed,
        }
    }

    pub fn checked_conversion(self) -> Option<vn_core::ValueConv> {
        use vn_core::ValueConv;
        match self {
            SlotKind::Int => Some(ValueConv::ExpectInt),
            SlotKind::U64 => Some(ValueConv::NarrowU64),
            SlotKind::Float => Some(ValueConv::ExpectFloat),
            SlotKind::F32 => Some(ValueConv::NarrowF32),
            SlotKind::Bool => Some(ValueConv::ExpectBool),
            SlotKind::Char => Some(ValueConv::ExpectChar),
            SlotKind::Variant => Some(ValueConv::ExpectVariant),
            SlotKind::Str => Some(ValueConv::ExpectStr),
            SlotKind::Ref => Some(ValueConv::ExpectRef),
            SlotKind::Dynamic => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum SlotClass {
    Gpr,
    Uns,
    Fpr,
    Fpr32,
    Ref,
    Dyn,
}

impl SlotClass {
    #[inline(always)]
    pub fn of_kind(kind: SlotKind) -> Self {
        match kind {
            SlotKind::Int => SlotClass::Gpr,
            SlotKind::U64 => SlotClass::Uns,
            SlotKind::Float => SlotClass::Fpr,
            SlotKind::F32 => SlotClass::Fpr32,
            SlotKind::Ref => SlotClass::Ref,
            SlotKind::Dynamic
            | SlotKind::Bool
            | SlotKind::Char
            | SlotKind::Variant
            | SlotKind::Str => SlotClass::Dyn,
        }
    }

    #[inline(always)]
    pub fn is_float(self) -> bool {
        matches!(self, SlotClass::Fpr | SlotClass::Fpr32)
    }

    #[inline(always)]
    pub fn index(self) -> usize {
        match self {
            SlotClass::Gpr | SlotClass::Uns => 0,
            SlotClass::Fpr | SlotClass::Fpr32 => 1,
            SlotClass::Ref => 2,
            SlotClass::Dyn => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct RegisterMeta {
    pub kind: SlotKind,
}

#[derive(Debug)]
pub struct FrameLayout {
    pub slots: Vec<(SlotClass, u32)>,

    pub counts: [u32; 4],
}

impl FrameLayout {
    pub fn for_proto(proto: &crate::FunctionProto) -> Self {
        let n = proto.register_count as usize;
        let mut slots = Vec::with_capacity(n);
        let mut counts = [0u32; 4];
        for r in 0..n {
            let kind = proto
                .register_meta
                .get(r)
                .map(|m| m.kind)
                .unwrap_or(SlotKind::Dynamic);
            let class = SlotClass::of_kind(kind);
            let idx = counts[class.index()];
            counts[class.index()] += 1;
            slots.push((class, idx));
        }
        Self { slots, counts }
    }

    #[inline(always)]
    pub fn class_of(&self, reg: usize) -> SlotClass {
        self.slots
            .get(reg)
            .map(|(c, _)| *c)
            .unwrap_or(SlotClass::Dyn)
    }

    #[inline(always)]
    pub fn idx_of(&self, reg: usize) -> u32 {
        self.slots.get(reg).map(|(_, i)| *i).unwrap_or(0)
    }
}
