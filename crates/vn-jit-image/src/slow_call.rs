#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlowCall {
    NoCachedClass,
    SlotOutOfRange,
    StaleVtable,
    CalleeNotClosure,
    CalleeNotNative,
    SignatureMismatch,
    StaleEpoch,
    UnsupportedShape,
    DirectSiteMiss,
}

impl SlowCall {
    pub const ALL: [Self; 9] = [
        Self::NoCachedClass,
        Self::SlotOutOfRange,
        Self::StaleVtable,
        Self::CalleeNotClosure,
        Self::CalleeNotNative,
        Self::SignatureMismatch,
        Self::StaleEpoch,
        Self::UnsupportedShape,
        Self::DirectSiteMiss,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::NoCachedClass => "receiver class not cached at the site",
            Self::SlotOutOfRange => "slot outside the class vtable",
            Self::StaleVtable => "cached entry is not a current compiled method",
            Self::CalleeNotClosure => "callee is not a closure",
            Self::CalleeNotNative => "callee has no native entry",
            Self::SignatureMismatch => "callee native signature differs from the site",
            Self::StaleEpoch => "callee code belongs to another epoch",
            Self::UnsupportedShape => "site signature has no native form",
            Self::DirectSiteMiss => "direct call site not filled for this callee",
        }
    }
}
